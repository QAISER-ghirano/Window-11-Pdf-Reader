namespace PdfReader.Core.Models;

public sealed class PdfLibraryEntry
{
    public string Key { get; set; } = string.Empty;
    public string FilePath { get; set; } = string.Empty;
    public string FileName { get; set; } = string.Empty;
    public long FileSizeBytes { get; set; }
    public long LastWriteUtcTicks { get; set; }
    public int PageCount { get; set; }
    public int LastReadPage { get; set; } = 1;
    public DateTimeOffset LastOpenedUtc { get; set; } = DateTimeOffset.UtcNow;
    public bool IsPinned { get; set; }
    public bool IsIndexed { get; set; }
    public int IndexedPageCount { get; set; }
    public int TotalWordCount { get; set; }
    public int CoverWidth { get; set; }
    public int CoverHeight { get; set; }
    public long CacheBytes { get; set; }

    public PdfLibraryEntry Clone() => new()
    {
        Key = Key,
        FilePath = FilePath,
        FileName = FileName,
        FileSizeBytes = FileSizeBytes,
        LastWriteUtcTicks = LastWriteUtcTicks,
        PageCount = PageCount,
        LastReadPage = LastReadPage,
        LastOpenedUtc = LastOpenedUtc,
        IsPinned = IsPinned,
        IsIndexed = IsIndexed,
        IndexedPageCount = IndexedPageCount,
        TotalWordCount = TotalWordCount,
        CoverWidth = CoverWidth,
        CoverHeight = CoverHeight,
        CacheBytes = CacheBytes
    };
}

public sealed class PdfDocumentIndex
{
    public string FilePath { get; set; } = string.Empty;
    public long FileSizeBytes { get; set; }
    public long LastWriteUtcTicks { get; set; }
    public int PageCount { get; set; }
    public List<PdfPageInfo> Pages { get; set; } = new();
    public List<BookmarkItem> Bookmarks { get; set; } = new();
    public List<string> PageTexts { get; set; } = new();
    public int TotalWordCount { get; set; }
}

public sealed record CachedCoverBitmap(int Width, int Height, byte[] BgraPixels);

public sealed record IndexingProgressInfo(
    string FilePath,
    int IndexedPages,
    int TotalPages,
    bool IsCompleted);
