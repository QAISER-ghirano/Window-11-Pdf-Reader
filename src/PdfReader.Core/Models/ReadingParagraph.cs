namespace PdfReader.Core.Models;

public sealed record ReadingWordSpan(
    int TextStart,
    int TextLength,
    int PdfCharStart,
    int PdfCharCount,
    IReadOnlyList<PdfRect> Rects);

public sealed record ReadingParagraph(
    int Index,
    int PageIndex,
    string Text,
    IReadOnlyList<ReadingWordSpan> Words,
    IReadOnlyList<PdfRect> ParagraphRects);
