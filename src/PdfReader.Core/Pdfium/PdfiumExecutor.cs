using System.Collections.Concurrent;

namespace PdfReader.Core.Pdfium;

public enum PdfWorkPriority
{
    High = 0,
    Normal = 1,
    Low = 2
}

/// <summary>
/// Serializes all unmanaged PDFium operations onto a dedicated background worker thread
/// because PDFium handles are not thread-safe. High-priority viewport renders preempt thumbnails.
/// </summary>
public sealed class PdfiumExecutor : IDisposable
{
    private sealed class WorkItem
    {
        public required Action InvokeAction { get; init; }
        public required CancellationToken CancellationToken { get; init; }
    }

    private readonly ConcurrentQueue<WorkItem> _highQueue = new();
    private readonly ConcurrentQueue<WorkItem> _normalQueue = new();
    private readonly ConcurrentQueue<WorkItem> _lowQueue = new();
    private readonly SemaphoreSlim _signal = new(0);
    private readonly Thread _workerThread;
    private volatile bool _disposed;

    public PdfiumExecutor(string threadName = "PdfiumWorker")
    {
        _workerThread = new Thread(RunLoop)
        {
            IsBackground = true,
            Name = threadName
        };
        _workerThread.Start();
    }

    public Task RunAsync(
        Action action,
        PdfWorkPriority priority = PdfWorkPriority.Normal,
        CancellationToken cancellationToken = default)
    {
        return RunAsync<object?>(() =>
        {
            action();
            return null;
        }, priority, cancellationToken);
    }

    public Task<T> RunAsync<T>(
        Func<T> func,
        PdfWorkPriority priority = PdfWorkPriority.Normal,
        CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        if (cancellationToken.IsCancellationRequested)
        {
            return Task.FromCanceled<T>(cancellationToken);
        }

        var tcs = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        var item = new WorkItem
        {
            CancellationToken = cancellationToken,
            InvokeAction = () =>
            {
                if (cancellationToken.IsCancellationRequested)
                {
                    tcs.TrySetCanceled(cancellationToken);
                    return;
                }

                try
                {
                    T result = func();
                    tcs.TrySetResult(result);
                }
                catch (OperationCanceledException oce)
                {
                    tcs.TrySetCanceled(oce.CancellationToken);
                }
                catch (Exception ex)
                {
                    tcs.TrySetException(ex);
                }
            }
        };

        ConcurrentQueue<WorkItem> queue = priority switch
        {
            PdfWorkPriority.High => _highQueue,
            PdfWorkPriority.Low => _lowQueue,
            _ => _normalQueue
        };

        queue.Enqueue(item);
        _signal.Release();
        return tcs.Task;
    }

    private void RunLoop()
    {
        while (!_disposed || !_highQueue.IsEmpty || !_normalQueue.IsEmpty || !_lowQueue.IsEmpty)
        {
            _signal.Wait();

            if (TryDequeueNext(out WorkItem? item) && item is not null)
            {
                item.InvokeAction();
            }
        }
    }

    private bool TryDequeueNext(out WorkItem? item)
    {
        if (_highQueue.TryDequeue(out item))
        {
            return true;
        }
        if (_normalQueue.TryDequeue(out item))
        {
            return true;
        }
        return _lowQueue.TryDequeue(out item);
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _signal.Release();
        if (Thread.CurrentThread != _workerThread && _workerThread.IsAlive)
        {
            _workerThread.Join(TimeSpan.FromSeconds(3));
        }
        _signal.Dispose();
    }
}
