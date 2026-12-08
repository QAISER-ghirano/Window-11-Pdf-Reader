namespace PdfReader.Core.Models;

public sealed class BookmarkItem
{
    public string Title { get; set; } = string.Empty;
    public int? TargetPageIndex { get; set; }
    public double? TargetY { get; set; }
    public List<BookmarkItem> Children { get; set; } = new();
}
