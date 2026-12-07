namespace PdfReader.Core.Models;

public sealed record SearchMatch(
    int PageIndex,
    int CharIndex,
    int CharCount,
    string Snippet,
    IReadOnlyList<PdfRect> Rects);
