using PdfReader.Core.Pdfium;

namespace PdfReader.Core.Services;

public readonly record struct PageCacheKey(
    int PageIndex,
    int ZoomPercentBucket,
    int RotationDeltaDegrees,
    bool DarkModeInversion,
    int DocumentRevision);

/// <summary>
/// Thread-safe, memory-bounded LRU cache for rendered PDF page bitmaps and lazy thumbnails,
/// with in-flight request deduplication.
/// </summary>
public sealed class PageRenderCache : IDisposable
{
    private sealed class CacheEntry
    {
        public required PageCacheKey Key { get; init; }
        public required RenderedPageBuffer Buffer { get; init; }
        public required LinkedListNode<PageCacheKey> LruNode { get; set; }
    }

    private readonly PdfDocumentSession _session;
    private readonly long _maxBytes;
    private readonly object _gate = new();
    private readonly Dictionary<PageCacheKey, CacheEntry> _entries = new();
    private readonly LinkedList<PageCacheKey> _lru = new();
    private readonly Dictionary<PageCacheKey, Task<RenderedPageBuffer>> _inflight = new();
    private long _currentBytes;
    private bool _disposed;

    public PageRenderCache(PdfDocumentSession session, long maxBytes = 256L * 1024 * 1024)
    {
        _session = session;
        _maxBytes = maxBytes;
    }

    public Task<RenderedPageBuffer> GetOrRenderPageAsync(
        int pageIndex,
        double zoomScale,
        int rotationDeltaDegrees,
        bool darkModeInversion,
        int documentRevision,
        PdfWorkPriority priority = PdfWorkPriority.High,
        CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        int normalizedRot = ((rotationDeltaDegrees % 360) + 360) % 360;
        int zoomBucket = Math.Max(10, (int)Math.Round(zoomScale * 100.0));
        var key = new PageCacheKey(pageIndex, zoomBucket, normalizedRot, darkModeInversion, documentRevision);

        lock (_gate)
        {
            if (_entries.TryGetValue(key, out CacheEntry? existing))
            {
                _lru.Remove(existing.LruNode);
                _lru.AddFirst(existing.LruNode);
                return Task.FromResult(existing.Buffer);
            }

            if (_inflight.TryGetValue(key, out Task<RenderedPageBuffer>? inflightTask))
            {
                return inflightTask.WaitAsync(cancellationToken);
            }

            double actualScale = zoomBucket / 100.0;
            Task<RenderedPageBuffer> renderTask = RenderAndCacheAsync(key, actualScale, priority, cancellationToken);
            _inflight[key] = renderTask;
            return renderTask;
        }
    }

    private async Task<RenderedPageBuffer> RenderAndCacheAsync(
        PageCacheKey key,
        double scale,
        PdfWorkPriority priority,
        CancellationToken cancellationToken)
    {
        try
        {
            RenderedPageBuffer rendered = await _session.RenderPageAsync(
                key.PageIndex,
                scale,
                key.RotationDeltaDegrees,
                key.DarkModeInversion,
                includeAnnotations: true,
                forPrinting: false,
                priority: priority,
                cancellationToken: cancellationToken);

            lock (_gate)
            {
                if (!_disposed && !_entries.ContainsKey(key))
                {
                    var node = new LinkedListNode<PageCacheKey>(key);
                    _lru.AddFirst(node);
                    _entries[key] = new CacheEntry
                    {
                        Key = key,
                        Buffer = rendered,
                        LruNode = node
                    };
                    _currentBytes += rendered.BgraPixels.Length;
                    EvictIfNeededLocked();
                }
            }

            return rendered;
        }
        finally
        {
            lock (_gate)
            {
                _inflight.Remove(key);
            }
        }
    }

    private void EvictIfNeededLocked()
    {
        while (_currentBytes > _maxBytes && _lru.Last is { } oldestNode)
        {
            PageCacheKey oldestKey = oldestNode.Value;
            _lru.RemoveLast();
            if (_entries.Remove(oldestKey, out CacheEntry? removed))
            {
                _currentBytes -= removed.Buffer.BgraPixels.Length;
            }
        }
    }

    public void SeedPage(PageCacheKey key, RenderedPageBuffer buffer)
    {
        lock (_gate)
        {
            if (_disposed || _entries.ContainsKey(key))
            {
                return;
            }

            var node = new LinkedListNode<PageCacheKey>(key);
            _lru.AddFirst(node);
            _entries[key] = new CacheEntry
            {
                Key = key,
                Buffer = buffer,
                LruNode = node
            };
            _currentBytes += buffer.BgraPixels.Length;
            EvictIfNeededLocked();
        }
    }

    public void InvalidatePage(int pageIndex)
    {
        lock (_gate)
        {
            List<PageCacheKey>? toRemove = null;
            foreach (PageCacheKey key in _entries.Keys)
            {
                if (key.PageIndex == pageIndex)
                {
                    toRemove ??= new List<PageCacheKey>();
                    toRemove.Add(key);
                }
            }

            if (toRemove is null)
            {
                return;
            }

            foreach (PageCacheKey key in toRemove)
            {
                if (_entries.Remove(key, out CacheEntry? removed))
                {
                    _lru.Remove(removed.LruNode);
                    _currentBytes = Math.Max(0, _currentBytes - removed.Buffer.BgraPixels.Length);
                }
            }
        }
    }

    public void InvalidateAll()
    {
        lock (_gate)
        {
            _entries.Clear();
            _lru.Clear();
            _currentBytes = 0;
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        InvalidateAll();
    }
}
