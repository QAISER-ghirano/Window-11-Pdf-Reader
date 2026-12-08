using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace PdfReader.Core.Services;

/// <summary>
/// Manages the Home UI PDF library catalog plus an in-memory + persistent compressed disk
/// index &amp; render cache so large PDF books open, display, and search almost instantaneously
/// on subsequent opens.
/// </summary>
public sealed class PdfLibraryIndexService
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = false
    };

    private static readonly JsonSerializerOptions CatalogJsonOptions = new()
    {
        WriteIndented = true
    };

    private const int MaxMemoryIndices = 12;
    private const long MaxMemoryFileBytes = 128L * 1024 * 1024;
    private const int MaxMemoryWarmPages = 24;

    private readonly string _cacheRootDir;
    private readonly string _catalogPath;
    private readonly object _gate = new();

    private List<PdfLibraryEntry>? _catalog;
    private readonly Dictionary<string, PdfDocumentIndex> _memoryIndices = new(StringComparer.OrdinalIgnoreCase);
    private readonly LinkedList<string> _memoryIndexLru = new();

    private readonly Dictionary<string, (long Size, long Ticks, byte[] Bytes)> _memoryFileBytes = new(StringComparer.OrdinalIgnoreCase);
    private readonly LinkedList<string> _memoryFileLru = new();
    private long _memoryFileBytesTotal;

    private readonly Dictionary<string, (int ZoomBucket, RenderedPageBuffer Buffer)> _memoryWarmPages = new(StringComparer.OrdinalIgnoreCase);
    private readonly LinkedList<string> _memoryWarmLru = new();

    public static PdfLibraryIndexService Shared { get; } = new(
        Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "PdfReader",
            "library-cache"));

    public event EventHandler? LibraryChanged;

    public PdfLibraryIndexService(string cacheRootDir)
    {
        _cacheRootDir = cacheRootDir;
        _catalogPath = Path.Combine(_cacheRootDir, "library.json");
    }

    public string CacheRootDirectory => _cacheRootDir;

    public static string ComputeKey(string filePath)
    {
        string normalized = Path.GetFullPath(filePath).ToUpperInvariant();
        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(normalized));
        return Convert.ToHexString(hash)[..24].ToLowerInvariant();
    }

    public static (long SizeBytes, long LastWriteUtcTicks) GetFileFingerprint(string filePath)
    {
        var fi = new FileInfo(filePath);
        if (!fi.Exists)
        {
            return (0, 0);
        }
        return (fi.Length, fi.LastWriteTimeUtc.Ticks);
    }

    public IReadOnlyList<PdfLibraryEntry> GetLibraryEntries()
    {
        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            return _catalog!
                .OrderByDescending(e => e.IsPinned)
                .ThenByDescending(e => e.LastOpenedUtc)
                .Select(e => e.Clone())
                .ToList();
        }
    }

    public long GetTotalCacheBytes()
    {
        try
        {
            if (!Directory.Exists(_cacheRootDir))
            {
                return 0;
            }

            long total = 0;
            foreach (string file in Directory.EnumerateFiles(_cacheRootDir))
            {
                try { total += new FileInfo(file).Length; } catch { }
            }
            return total;
        }
        catch
        {
            return 0;
        }
    }

    /// <summary>
    /// Reads PDF file bytes from fast RAM cache when unchanged, falling back to disk and caching
    /// in RAM for instant subsequent opens within the session.
    /// </summary>
    public async Task<byte[]> ReadFileBytesCachedAsync(string filePath, CancellationToken ct = default)
    {
        string key = ComputeKey(filePath);
        (long size, long ticks) = GetFileFingerprint(filePath);

        lock (_gate)
        {
            if (_memoryFileBytes.TryGetValue(key, out var cached) &&
                cached.Size == size &&
                cached.Ticks == ticks)
            {
                TouchLru(_memoryFileLru, key);
                return cached.Bytes;
            }
        }

        byte[] bytes = await File.ReadAllBytesAsync(filePath, ct);

        if (bytes.Length <= MaxMemoryFileBytes / 2)
        {
            lock (_gate)
            {
                if (_memoryFileBytes.TryGetValue(key, out var prev))
                {
                    _memoryFileBytesTotal -= prev.Bytes.Length;
                }

                _memoryFileBytes[key] = (size, ticks, bytes);
                _memoryFileBytesTotal += bytes.Length;
                TouchLru(_memoryFileLru, key);

                while (_memoryFileBytesTotal > MaxMemoryFileBytes && _memoryFileLru.Last is { } oldest)
                {
                    string oldestKey = oldest.Value;
                    _memoryFileLru.RemoveLast();
                    if (_memoryFileBytes.Remove(oldestKey, out var removed))
                    {
                        _memoryFileBytesTotal -= removed.Bytes.Length;
                    }
                }
            }
        }

        return bytes;
    }

    /// <summary>
    /// Attempts to load a valid (matching file size + timestamp) cached index from memory or disk.
    /// </summary>
    public PdfDocumentIndex? TryLoadValidIndex(string filePath)
    {
        if (string.IsNullOrWhiteSpace(filePath) || !File.Exists(filePath))
        {
            return null;
        }

        string key = ComputeKey(filePath);
        (long size, long ticks) = GetFileFingerprint(filePath);

        lock (_gate)
        {
            if (_memoryIndices.TryGetValue(key, out PdfDocumentIndex? mem) &&
                mem.FileSizeBytes == size &&
                mem.LastWriteUtcTicks == ticks)
            {
                TouchLru(_memoryIndexLru, key);
                return mem;
            }
        }

        string idxPath = GetIndexFilePath(key);
        if (!File.Exists(idxPath))
        {
            return null;
        }

        try
        {
            using FileStream fs = File.OpenRead(idxPath);
            using var gz = new GZipStream(fs, CompressionMode.Decompress);
            PdfDocumentIndex? loaded = JsonSerializer.Deserialize<PdfDocumentIndex>(gz, JsonOptions);
            if (loaded is null ||
                loaded.FileSizeBytes != size ||
                loaded.LastWriteUtcTicks != ticks ||
                loaded.PageCount <= 0 ||
                loaded.Pages.Count != loaded.PageCount)
            {
                return null;
            }

            StoreMemoryIndex(key, loaded);
            return loaded;
        }
        catch
        {
            return null;
        }
    }

    public PdfLibraryEntry RecordDocumentOpened(string filePath, int pageCount, PdfDocumentIndex? existingIndex = null)
    {
        string fullPath = Path.GetFullPath(filePath);
        string key = ComputeKey(fullPath);
        (long size, long ticks) = GetFileFingerprint(fullPath);

        PdfLibraryEntry snapshot;
        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            PdfLibraryEntry? entry = _catalog!.FirstOrDefault(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            if (entry is null)
            {
                entry = new PdfLibraryEntry
                {
                    Key = key,
                    FilePath = fullPath,
                    FileName = Path.GetFileName(fullPath),
                    LastReadPage = 1
                };
                _catalog!.Add(entry);
            }

            bool fileModified = entry.FileSizeBytes != size || entry.LastWriteUtcTicks != ticks;
            entry.FilePath = fullPath;
            entry.FileName = Path.GetFileName(fullPath);
            entry.FileSizeBytes = size;
            entry.LastWriteUtcTicks = ticks;
            entry.PageCount = pageCount;
            entry.LastOpenedUtc = DateTimeOffset.UtcNow;
            if (entry.LastReadPage < 1 || entry.LastReadPage > Math.Max(1, pageCount))
            {
                entry.LastReadPage = 1;
            }

            if (existingIndex is not null &&
                existingIndex.FileSizeBytes == size &&
                existingIndex.LastWriteUtcTicks == ticks)
            {
                entry.IsIndexed = true;
                entry.IndexedPageCount = existingIndex.PageCount;
                entry.TotalWordCount = existingIndex.TotalWordCount;
            }
            else if (fileModified)
            {
                entry.IsIndexed = false;
                entry.IndexedPageCount = 0;
                entry.TotalWordCount = 0;
            }

            entry.CacheBytes = ComputeEntryCacheBytes(key);
            SaveCatalogLocked();
            snapshot = entry.Clone();
        }

        LibraryChanged?.Invoke(this, EventArgs.Empty);
        return snapshot;
    }

    public void UpdateLastReadPage(string filePath, int pageNumber1Based)
    {
        if (string.IsNullOrWhiteSpace(filePath))
        {
            return;
        }

        string key = ComputeKey(filePath);
        bool changed = false;
        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            PdfLibraryEntry? entry = _catalog!.FirstOrDefault(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            if (entry is not null && entry.LastReadPage != pageNumber1Based)
            {
                entry.LastReadPage = Math.Clamp(pageNumber1Based, 1, Math.Max(1, entry.PageCount));
                SaveCatalogLocked();
                changed = true;
            }
        }

        if (changed)
        {
            LibraryChanged?.Invoke(this, EventArgs.Empty);
        }
    }

    public void TogglePin(string key)
    {
        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            PdfLibraryEntry? entry = _catalog!.FirstOrDefault(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            if (entry is null)
            {
                return;
            }

            entry.IsPinned = !entry.IsPinned;
            SaveCatalogLocked();
        }

        LibraryChanged?.Invoke(this, EventArgs.Empty);
    }

    public void RemoveEntryAndCache(string key)
    {
        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            _catalog!.RemoveAll(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            _memoryIndices.Remove(key);
            _memoryIndexLru.Remove(key);
            if (_memoryFileBytes.Remove(key, out var removedFile))
            {
                _memoryFileBytesTotal = Math.Max(0, _memoryFileBytesTotal - removedFile.Bytes.Length);
                _memoryFileLru.Remove(key);
            }
            RemoveWarmPagesForKeyLocked(key);
            SaveCatalogLocked();
        }

        TryDeleteFile(GetIndexFilePath(key));
        TryDeleteFile(GetThumbFilePath(key));
        DeleteWarmPageFiles(key);
        LibraryChanged?.Invoke(this, EventArgs.Empty);
    }

    public void ClearAllCache(bool keepLibraryList = true)
    {
        lock (_gate)
        {
            _memoryIndices.Clear();
            _memoryIndexLru.Clear();
            _memoryFileBytes.Clear();
            _memoryFileLru.Clear();
            _memoryFileBytesTotal = 0;
            _memoryWarmPages.Clear();
            _memoryWarmLru.Clear();

            EnsureCatalogLoadedLocked();
            if (keepLibraryList)
            {
                foreach (PdfLibraryEntry entry in _catalog!)
                {
                    entry.IsIndexed = false;
                    entry.IndexedPageCount = 0;
                    entry.TotalWordCount = 0;
                    entry.CoverWidth = 0;
                    entry.CoverHeight = 0;
                    entry.CacheBytes = 0;
                }
            }
            else
            {
                _catalog!.Clear();
            }

            if (Directory.Exists(_cacheRootDir))
            {
                foreach (string file in Directory.EnumerateFiles(_cacheRootDir))
                {
                    if (!string.Equals(file, _catalogPath, StringComparison.OrdinalIgnoreCase))
                    {
                        TryDeleteFile(file);
                    }
                }
            }

            SaveCatalogLocked();
        }

        LibraryChanged?.Invoke(this, EventArgs.Empty);
    }

    /// <summary>
    /// Indexes a live PdfDocumentSession in the background: captures cover thumbnail, extracts
    /// full-text page index at Low priority, and persists compressed index + metadata to memory &amp; disk.
    /// </summary>
    public async Task<PdfDocumentIndex?> BuildAndSaveIndexAsync(
        PdfDocumentSession session,
        IProgress<IndexingProgressInfo>? progress = null,
        CancellationToken cancellationToken = default)
    {
        if (string.IsNullOrWhiteSpace(session.FilePath) || !File.Exists(session.FilePath))
        {
            return null;
        }

        string fullPath = Path.GetFullPath(session.FilePath);
        string key = ComputeKey(fullPath);
        (long size, long ticks) = GetFileFingerprint(fullPath);

        Directory.CreateDirectory(_cacheRootDir);

        // 1. Ensure crisp cover thumbnail exists for Home UI cards
        if (!File.Exists(GetThumbFilePath(key)))
        {
            try
            {
                PdfPageInfo p0 = session.Pages[0];
                double thumbScale = Math.Clamp(220.0 / Math.Max(1.0, p0.WidthPoints), 0.15, 0.65);
                RenderedPageBuffer cover = await session.RenderPageAsync(
                    0,
                    thumbScale,
                    0,
                    darkModeInversion: false,
                    includeAnnotations: true,
                    forPrinting: false,
                    priority: PdfWorkPriority.Low,
                    cancellationToken: cancellationToken);
                SaveCoverThumbnail(key, cover.PixelWidth, cover.PixelHeight, cover.BgraPixels);
            }
            catch (OperationCanceledException) { throw; }
            catch { /* non-fatal thumbnail error */ }
        }

        // 2. Extract full-text search index page-by-page at Low priority so UI stays 60fps
        int totalPages = session.PageCount;
        var pageTexts = new List<string>(totalPages);
        int totalWords = 0;

        for (int p = 0; p < totalPages; p++)
        {
            cancellationToken.ThrowIfCancellationRequested();
            string text = await session.ExtractPagePlainTextAsync(p, PdfWorkPriority.Low, cancellationToken);
            pageTexts.Add(text);
            totalWords += CountWords(text);

            if ((p + 1) % 8 == 0 || p + 1 == totalPages)
            {
                progress?.Report(new IndexingProgressInfo(fullPath, p + 1, totalPages, IsCompleted: false));
            }
        }

        var docIndex = new PdfDocumentIndex
        {
            FilePath = fullPath,
            FileSizeBytes = size,
            LastWriteUtcTicks = ticks,
            PageCount = totalPages,
            Pages = session.Pages.ToList(),
            Bookmarks = session.Bookmarks.ToList(),
            PageTexts = pageTexts,
            TotalWordCount = totalWords
        };

        SaveIndexToDisk(key, docIndex);
        StoreMemoryIndex(key, docIndex);

        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            PdfLibraryEntry? entry = _catalog!.FirstOrDefault(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            if (entry is not null)
            {
                entry.FileSizeBytes = size;
                entry.LastWriteUtcTicks = ticks;
                entry.PageCount = totalPages;
                entry.IsIndexed = true;
                entry.IndexedPageCount = totalPages;
                entry.TotalWordCount = totalWords;
                entry.CacheBytes = ComputeEntryCacheBytes(key);
                SaveCatalogLocked();
            }
        }

        progress?.Report(new IndexingProgressInfo(fullPath, totalPages, totalPages, IsCompleted: true));
        LibraryChanged?.Invoke(this, EventArgs.Empty);
        return docIndex;
    }

    public CachedCoverBitmap? LoadCoverThumbnail(string key)
    {
        string thumbPath = GetThumbFilePath(key);
        if (!File.Exists(thumbPath))
        {
            return null;
        }

        try
        {
            using FileStream fs = File.OpenRead(thumbPath);
            using var gz = new GZipStream(fs, CompressionMode.Decompress);
            using var br = new BinaryReader(gz);
            int w = br.ReadInt32();
            int h = br.ReadInt32();
            int len = br.ReadInt32();
            if (w <= 0 || h <= 0 || len != w * h * 4 || len > 8 * 1024 * 1024)
            {
                return null;
            }
            byte[] pixels = br.ReadBytes(len);
            return pixels.Length == len ? new CachedCoverBitmap(w, h, pixels) : null;
        }
        catch
        {
            return null;
        }
    }

    public void SaveWarmRenderedPage(string filePath, int zoomBucket, RenderedPageBuffer buffer)
    {
        if (string.IsNullOrWhiteSpace(filePath) || buffer.BgraPixels.Length > 24 * 1024 * 1024)
        {
            return;
        }

        string key = ComputeKey(filePath);
        string memKey = $"{key}:{buffer.PageIndex}:{zoomBucket}";

        lock (_gate)
        {
            _memoryWarmPages[memKey] = (zoomBucket, buffer);
            TouchLru(_memoryWarmLru, memKey);
            while (_memoryWarmPages.Count > MaxMemoryWarmPages && _memoryWarmLru.Last is { } oldest)
            {
                string oldK = oldest.Value;
                _memoryWarmLru.RemoveLast();
                _memoryWarmPages.Remove(oldK);
            }
        }

        // Persist page 0 warm render to disk for instant cold-start reopen
        if (buffer.PageIndex == 0)
        {
            try
            {
                Directory.CreateDirectory(_cacheRootDir);
                string warmPath = GetWarmPageFilePath(key, buffer.PageIndex);
                string tmp = warmPath + ".tmp";
                using (FileStream fs = File.Create(tmp))
                using (var gz = new GZipStream(fs, CompressionLevel.Fastest))
                using (var bw = new BinaryWriter(gz))
                {
                    (long size, long ticks) = GetFileFingerprint(filePath);
                    bw.Write(size);
                    bw.Write(ticks);
                    bw.Write(zoomBucket);
                    bw.Write(buffer.PixelWidth);
                    bw.Write(buffer.PixelHeight);
                    bw.Write(buffer.BgraPixels.Length);
                    bw.Write(buffer.BgraPixels);
                }
                File.Move(tmp, warmPath, overwrite: true);
            }
            catch
            {
                // Best-effort warm cache write
            }
        }
    }

    public (int ZoomBucket, RenderedPageBuffer Buffer)? TryLoadWarmRenderedPage(string filePath, int pageIndex)
    {
        if (string.IsNullOrWhiteSpace(filePath) || !File.Exists(filePath))
        {
            return null;
        }

        string key = ComputeKey(filePath);
        string prefix = $"{key}:{pageIndex}:";
        lock (_gate)
        {
            foreach (KeyValuePair<string, (int ZoomBucket, RenderedPageBuffer Buffer)> kv in _memoryWarmPages)
            {
                if (kv.Key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
                {
                    TouchLru(_memoryWarmLru, kv.Key);
                    return kv.Value;
                }
            }
        }

        string warmPath = GetWarmPageFilePath(key, pageIndex);
        if (!File.Exists(warmPath))
        {
            return null;
        }

        try
        {
            (long size, long ticks) = GetFileFingerprint(filePath);
            using FileStream fs = File.OpenRead(warmPath);
            using var gz = new GZipStream(fs, CompressionMode.Decompress);
            using var br = new BinaryReader(gz);
            long cachedSize = br.ReadInt64();
            long cachedTicks = br.ReadInt64();
            if (cachedSize != size || cachedTicks != ticks)
            {
                return null;
            }

            int zoomBucket = br.ReadInt32();
            int w = br.ReadInt32();
            int h = br.ReadInt32();
            int len = br.ReadInt32();
            if (w <= 0 || h <= 0 || len != w * h * 4 || len > 24 * 1024 * 1024)
            {
                return null;
            }
            byte[] pixels = br.ReadBytes(len);
            if (pixels.Length != len)
            {
                return null;
            }

            var buf = new RenderedPageBuffer(pageIndex, w, h, pixels);
            return (zoomBucket, buf);
        }
        catch
        {
            return null;
        }
    }

    private void SaveCoverThumbnail(string key, int width, int height, byte[] bgraPixels)
    {
        Directory.CreateDirectory(_cacheRootDir);
        string thumbPath = GetThumbFilePath(key);
        string tmp = thumbPath + ".tmp";
        using (FileStream fs = File.Create(tmp))
        using (var gz = new GZipStream(fs, CompressionLevel.Fastest))
        using (var bw = new BinaryWriter(gz))
        {
            bw.Write(width);
            bw.Write(height);
            bw.Write(bgraPixels.Length);
            bw.Write(bgraPixels);
        }
        File.Move(tmp, thumbPath, overwrite: true);

        lock (_gate)
        {
            EnsureCatalogLoadedLocked();
            PdfLibraryEntry? entry = _catalog!.FirstOrDefault(e => string.Equals(e.Key, key, StringComparison.OrdinalIgnoreCase));
            if (entry is not null)
            {
                entry.CoverWidth = width;
                entry.CoverHeight = height;
                entry.CacheBytes = ComputeEntryCacheBytes(key);
                SaveCatalogLocked();
            }
        }
    }

    private void SaveIndexToDisk(string key, PdfDocumentIndex index)
    {
        Directory.CreateDirectory(_cacheRootDir);
        string idxPath = GetIndexFilePath(key);
        string tmp = idxPath + ".tmp";
        using (FileStream fs = File.Create(tmp))
        using (var gz = new GZipStream(fs, CompressionLevel.Fastest))
        {
            JsonSerializer.Serialize(gz, index, JsonOptions);
        }
        File.Move(tmp, idxPath, overwrite: true);
    }

    private void StoreMemoryIndex(string key, PdfDocumentIndex index)
    {
        lock (_gate)
        {
            _memoryIndices[key] = index;
            TouchLru(_memoryIndexLru, key);
            while (_memoryIndices.Count > MaxMemoryIndices && _memoryIndexLru.Last is { } oldest)
            {
                string oldKey = oldest.Value;
                _memoryIndexLru.RemoveLast();
                _memoryIndices.Remove(oldKey);
            }
        }
    }

    private void EnsureCatalogLoadedLocked()
    {
        if (_catalog is not null)
        {
            return;
        }

        try
        {
            if (File.Exists(_catalogPath))
            {
                string json = File.ReadAllText(_catalogPath);
                _catalog = JsonSerializer.Deserialize<List<PdfLibraryEntry>>(json, CatalogJsonOptions) ?? new List<PdfLibraryEntry>();
                return;
            }
        }
        catch
        {
            // Fall back to empty catalog if corrupted
        }

        _catalog = new List<PdfLibraryEntry>();
    }

    private void SaveCatalogLocked()
    {
        try
        {
            Directory.CreateDirectory(_cacheRootDir);
            string tmp = _catalogPath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(_catalog, CatalogJsonOptions));
            File.Move(tmp, _catalogPath, overwrite: true);
        }
        catch
        {
            // Best-effort persistence
        }
    }

    private long ComputeEntryCacheBytes(string key)
    {
        long total = 0;
        foreach (string path in new[] { GetIndexFilePath(key), GetThumbFilePath(key), GetWarmPageFilePath(key, 0) })
        {
            if (File.Exists(path))
            {
                try { total += new FileInfo(path).Length; } catch { }
            }
        }
        return total;
    }

    private void RemoveWarmPagesForKeyLocked(string key)
    {
        string prefix = key + ":";
        List<string> keys = _memoryWarmPages.Keys.Where(k => k.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)).ToList();
        foreach (string k in keys)
        {
            _memoryWarmPages.Remove(k);
            _memoryWarmLru.Remove(k);
        }
    }

    private void DeleteWarmPageFiles(string key)
    {
        try
        {
            if (!Directory.Exists(_cacheRootDir)) return;
            foreach (string f in Directory.EnumerateFiles(_cacheRootDir, $"{key}_p*.bgra.gz"))
            {
                TryDeleteFile(f);
            }
        }
        catch { }
    }

    public void SaveCustomBookmarks(string filePath, IEnumerable<BookmarkItem> bookmarks)
    {
        if (string.IsNullOrWhiteSpace(filePath))
        {
            return;
        }

        string key = ComputeKey(filePath);
        List<BookmarkItem> list = bookmarks.ToList();
        try
        {
            Directory.CreateDirectory(_cacheRootDir);
            string tocPath = GetTocFilePath(key);
            string tmp = tocPath + ".tmp";
            File.WriteAllText(tmp, JsonSerializer.Serialize(list, CatalogJsonOptions));
            File.Move(tmp, tocPath, overwrite: true);
        }
        catch { }

        lock (_gate)
        {
            if (_memoryIndices.TryGetValue(key, out PdfDocumentIndex? mem))
            {
                mem.Bookmarks = list;
            }
        }
    }

    public List<BookmarkItem>? TryLoadCustomBookmarks(string filePath)
    {
        if (string.IsNullOrWhiteSpace(filePath))
        {
            return null;
        }

        string tocPath = GetTocFilePath(ComputeKey(filePath));
        if (!File.Exists(tocPath))
        {
            return null;
        }

        try
        {
            string json = File.ReadAllText(tocPath);
            return JsonSerializer.Deserialize<List<BookmarkItem>>(json, CatalogJsonOptions);
        }
        catch
        {
            return null;
        }
    }

    private string GetIndexFilePath(string key) => Path.Combine(_cacheRootDir, $"{key}.idx.gz");
    private string GetThumbFilePath(string key) => Path.Combine(_cacheRootDir, $"{key}.thumb.gz");
    private string GetWarmPageFilePath(string key, int pageIndex) => Path.Combine(_cacheRootDir, $"{key}_p{pageIndex}.bgra.gz");
    private string GetTocFilePath(string key) => Path.Combine(_cacheRootDir, $"{key}.toc.json");

    private static void TouchLru(LinkedList<string> lru, string key)
    {
        LinkedListNode<string>? node = lru.Find(key);
        if (node is not null)
        {
            lru.Remove(node);
        }
        lru.AddFirst(key);
    }

    private static void TryDeleteFile(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                File.Delete(path);
            }
        }
        catch { }
    }

    private static int CountWords(string text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return 0;
        }

        int count = 0;
        bool inWord = false;
        foreach (char c in text)
        {
            if (char.IsLetterOrDigit(c))
            {
                if (!inWord)
                {
                    count++;
                    inWord = true;
                }
            }
            else
            {
                inWord = false;
            }
        }
        return count;
    }
}
