namespace PdfReader.Core.Models;

public sealed class BookmarkItem
{
    public string Title { get; init; } = string.Empty;
    public int? TargetPageIndex { get; init; }
    public double? TargetY { get; init; }
    public List<BookmarkItem> Children { get; } = new();
}
