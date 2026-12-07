using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using System.Runtime.InteropServices;
using System.Text;

namespace PdfReader.Core.Services;

public sealed record PageTextChar(int Index, char Char, PdfRect Bounds);

public sealed record PageTextLayout(
    int PageIndex,
    string FullText,
    IReadOnlyList<PageTextChar> Characters);

/// <summary>
/// Provides character-level geometry for text selection, Caret Browsing (F7) keyboard navigation,
/// and natural paragraph segmentation for Read Aloud synchronized highlighting.
/// </summary>
public static class PdfTextLayoutService
{
    public static unsafe Task<PageTextLayout> GetPageTextLayoutAsync(
        PdfDocumentSession session,
        int pageIndex,
        CancellationToken ct = default)
    {
        return session.ExecuteAsync((doc, _) =>
        {
            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return new PageTextLayout(pageIndex, string.Empty, Array.Empty<PageTextChar>());
            }

            try
            {
                IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                if (textPage == IntPtr.Zero)
                {
                    return new PageTextLayout(pageIndex, string.Empty, Array.Empty<PageTextChar>());
                }

                try
                {
                    int charCount = PdfiumNative.FPDFText_CountChars(textPage);
                    if (charCount <= 0)
                    {
                        return new PageTextLayout(pageIndex, string.Empty, Array.Empty<PageTextChar>());
                    }

                    var sb = new StringBuilder(charCount);
                    var chars = new List<PageTextChar>(charCount);

                    for (int i = 0; i < charCount; i++)
                    {
                        uint unicode = PdfiumNative.FPDFText_GetUnicode(textPage, i);
                        char ch = unicode is > 0 and <= char.MaxValue ? (char)unicode : ' ';
                        sb.Append(ch);

                        FS_RECTF loose;
                        PdfRect box = PdfiumNative.FPDFText_GetLooseCharBox(textPage, i, &loose) != 0
                            ? new PdfRect(loose.Left, loose.Top, loose.Right, loose.Bottom)
                            : default;

                        if (box.Width <= 0 && box.Height <= 0)
                        {
                            double l = 0, r = 0, b = 0, t = 0;
                            if (PdfiumNative.FPDFText_GetCharBox(textPage, i, &l, &r, &b, &t) != 0)
                            {
                                box = new PdfRect(l, t, r, b);
                            }
                        }

                        chars.Add(new PageTextChar(i, ch, box));
                    }

                    return new PageTextLayout(pageIndex, sb.ToString(), chars);
                }
                finally
                {
                    PdfiumNative.FPDFText_ClosePage(textPage);
                }
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }
        }, PdfWorkPriority.Normal, ct);
    }

    public static Task<int> GetCharIndexAtPointAsync(
        PdfDocumentSession session,
        int pageIndex,
        double pdfX,
        double pdfY,
        double tolerance = 12.0,
        CancellationToken ct = default)
    {
        return session.ExecuteAsync((doc, _) =>
        {
            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return -1;
            }

            try
            {
                IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                if (textPage == IntPtr.Zero)
                {
                    return -1;
                }

                try
                {
                    return PdfiumNative.FPDFText_GetCharIndexAtPos(textPage, pdfX, pdfY, tolerance, tolerance);
                }
                finally
                {
                    PdfiumNative.FPDFText_ClosePage(textPage);
                }
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }
        }, PdfWorkPriority.High, ct);
    }

    public static unsafe Task<(string Text, IReadOnlyList<PdfRect> Rects)> GetRangeTextAndRectsAsync(
        PdfDocumentSession session,
        int pageIndex,
        int startIndex,
        int endIndexInclusive,
        CancellationToken ct = default)
    {
        return session.ExecuteAsync((doc, _) =>
        {
            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return (string.Empty, (IReadOnlyList<PdfRect>)Array.Empty<PdfRect>());
            }

            try
            {
                IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                if (textPage == IntPtr.Zero)
                {
                    return (string.Empty, (IReadOnlyList<PdfRect>)Array.Empty<PdfRect>());
                }

                try
                {
                    int total = PdfiumNative.FPDFText_CountChars(textPage);
                    if (total <= 0)
                    {
                        return (string.Empty, (IReadOnlyList<PdfRect>)Array.Empty<PdfRect>());
                    }

                    int lo = Math.Clamp(Math.Min(startIndex, endIndexInclusive), 0, total - 1);
                    int hi = Math.Clamp(Math.Max(startIndex, endIndexInclusive), 0, total - 1);
                    int count = hi - lo + 1;

                    ushort[] buf = new ushort[count + 1];
                    fixed (ushort* p = buf)
                    {
                        PdfiumNative.FPDFText_GetText(textPage, lo, count, p);
                    }
                    string text = Encoding.Unicode.GetString(MemoryMarshal.AsBytes(buf.AsSpan(0, count))).TrimEnd('\0');

                    var rects = new List<PdfRect>();
                    int rectCount = PdfiumNative.FPDFText_CountRects(textPage, lo, count);
                    for (int r = 0; r < rectCount; r++)
                    {
                        double l = 0, t = 0, ri = 0, b = 0;
                        if (PdfiumNative.FPDFText_GetRect(textPage, r, &l, &t, &ri, &b) != 0)
                        {
                            rects.Add(new PdfRect(l, t, ri, b));
                        }
                    }

                    return (text, (IReadOnlyList<PdfRect>)rects);
                }
                finally
                {
                    PdfiumNative.FPDFText_ClosePage(textPage);
                }
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }
        }, PdfWorkPriority.High, ct);
    }

    public static CaretPosition MoveCaret(PageTextLayout layout, CaretPosition current, CaretMoveDirection direction)
    {
        if (layout.Characters.Count == 0)
        {
            return current;
        }

        int count = layout.Characters.Count;
        int idx = Math.Clamp(current.CharIndex, 0, count - 1);

        int nextIdx = direction switch
        {
            CaretMoveDirection.Left => Math.Max(0, idx - 1),
            CaretMoveDirection.Right => Math.Min(count - 1, idx + 1),
            CaretMoveDirection.WordLeft => MoveWordLeft(layout.FullText, idx),
            CaretMoveDirection.WordRight => MoveWordRight(layout.FullText, idx),
            CaretMoveDirection.LineStart => FindLineBounds(layout, idx).Start,
            CaretMoveDirection.LineEnd => FindLineBounds(layout, idx).End,
            CaretMoveDirection.Up => MoveVertical(layout, idx, up: true),
            CaretMoveDirection.Down => MoveVertical(layout, idx, up: false),
            _ => idx
        };

        return current with
        {
            CharIndex = nextIdx,
            CharBounds = layout.Characters[nextIdx].Bounds
        };
    }

    private static int MoveWordLeft(string text, int idx)
    {
        int i = Math.Max(0, idx - 1);
        while (i > 0 && char.IsWhiteSpace(text[i]))
        {
            i--;
        }
        while (i > 0 && !char.IsWhiteSpace(text[i - 1]))
        {
            i--;
        }
        return i;
    }

    private static int MoveWordRight(string text, int idx)
    {
        int i = Math.Min(text.Length - 1, idx + 1);
        while (i < text.Length - 1 && !char.IsWhiteSpace(text[i]))
        {
            i++;
        }
        while (i < text.Length - 1 && char.IsWhiteSpace(text[i]))
        {
            i++;
        }
        return i;
    }

    private static (int Start, int End) FindLineBounds(PageTextLayout layout, int idx)
    {
        double targetY = (layout.Characters[idx].Bounds.Top + layout.Characters[idx].Bounds.Bottom) / 2.0;
        double threshold = Math.Max(6.0, layout.Characters[idx].Bounds.Height * 0.75);

        int start = idx;
        while (start > 0)
        {
            char prevChar = layout.Characters[start - 1].Char;
            if (prevChar is '\n' or '\r')
            {
                break;
            }
            double py = (layout.Characters[start - 1].Bounds.Top + layout.Characters[start - 1].Bounds.Bottom) / 2.0;
            if (Math.Abs(py - targetY) > threshold && layout.Characters[start - 1].Bounds.Height > 0)
            {
                break;
            }
            start--;
        }

        int end = idx;
        while (end < layout.Characters.Count - 1)
        {
            char nextChar = layout.Characters[end + 1].Char;
            if (nextChar is '\n' or '\r')
            {
                break;
            }
            double ny = (layout.Characters[end + 1].Bounds.Top + layout.Characters[end + 1].Bounds.Bottom) / 2.0;
            if (Math.Abs(ny - targetY) > threshold && layout.Characters[end + 1].Bounds.Height > 0)
            {
                break;
            }
            end++;
        }

        return (start, end);
    }

    private static int MoveVertical(PageTextLayout layout, int idx, bool up)
    {
        PageTextChar cur = layout.Characters[idx];
        double curX = (cur.Bounds.Left + cur.Bounds.Right) / 2.0;
        double curY = (cur.Bounds.Top + cur.Bounds.Bottom) / 2.0;
        double lineTol = Math.Max(5.0, cur.Bounds.Height * 0.6);

        int bestIdx = idx;
        double bestVerticalDist = double.MaxValue;
        double bestHorizDist = double.MaxValue;

        foreach (PageTextChar candidate in layout.Characters)
        {
            if (candidate.Char is '\r' or '\n' || candidate.Bounds.Height <= 0)
            {
                continue;
            }

            double cy = (candidate.Bounds.Top + candidate.Bounds.Bottom) / 2.0;
            double dy = up ? cy - curY : curY - cy; // PDF Y increases upward!
            if (dy <= lineTol)
            {
                continue;
            }

            double cx = (candidate.Bounds.Left + candidate.Bounds.Right) / 2.0;
            double dx = Math.Abs(cx - curX);

            if (dy < bestVerticalDist - lineTol ||
                (Math.Abs(dy - bestVerticalDist) <= lineTol && dx < bestHorizDist))
            {
                bestVerticalDist = dy;
                bestHorizDist = dx;
                bestIdx = candidate.Index;
            }
        }

        return bestIdx;
    }

    public static async Task<IReadOnlyList<ReadingParagraph>> BuildReadingParagraphsAsync(
        PdfDocumentSession session,
        int startPageIndex = 0,
        CancellationToken ct = default)
    {
        var paragraphs = new List<ReadingParagraph>();
        int globalParaIndex = 0;

        for (int p = Math.Max(0, startPageIndex); p < session.PageCount; p++)
        {
            ct.ThrowIfCancellationRequested();
            PageTextLayout layout = await GetPageTextLayoutAsync(session, p, ct);
            if (layout.Characters.Count == 0)
            {
                continue;
            }

            // Split page characters into natural paragraphs on blank lines or large vertical gaps
            int segStart = 0;
            for (int i = 0; i < layout.Characters.Count; i++)
            {
                bool isEndOfPage = i == layout.Characters.Count - 1;
                bool isParagraphBreak = false;

                if (!isEndOfPage && layout.Characters[i].Char == '\n')
                {
                    int next = i + 1;
                    while (next < layout.Characters.Count && layout.Characters[next].Char is '\r' or ' ')
                    {
                        next++;
                    }
                    if (next < layout.Characters.Count && layout.Characters[next].Char == '\n')
                    {
                        isParagraphBreak = true;
                    }
                }

                if (isParagraphBreak || isEndOfPage)
                {
                    int segEnd = isEndOfPage ? i : i;
                    AddParagraphSegment(layout, segStart, segEnd, paragraphs, ref globalParaIndex);
                    segStart = i + 1;
                }
            }
        }

        return paragraphs;
    }

    private static void AddParagraphSegment(
        PageTextLayout layout,
        int segStart,
        int segEnd,
        List<ReadingParagraph> output,
        ref int globalParaIndex)
    {
        if (segEnd < segStart)
        {
            return;
        }

        var sb = new StringBuilder();
        var words = new List<ReadingWordSpan>();
        var paraRects = new List<PdfRect>();

        int i = segStart;
        while (i <= segEnd)
        {
            while (i <= segEnd && char.IsWhiteSpace(layout.Characters[i].Char))
            {
                i++;
            }
            if (i > segEnd)
            {
                break;
            }

            int wordPdfStart = i;
            int textStart = sb.Length > 0 ? sb.Length + 1 : 0;
            if (sb.Length > 0)
            {
                sb.Append(' ');
            }

            var wordRects = new List<PdfRect>();
            while (i <= segEnd && !char.IsWhiteSpace(layout.Characters[i].Char))
            {
                PageTextChar c = layout.Characters[i];
                sb.Append(c.Char);
                if (c.Bounds.Width > 0 && c.Bounds.Height > 0)
                {
                    wordRects.Add(c.Bounds);
                    paraRects.Add(c.Bounds);
                }
                i++;
            }

            int wordLen = sb.Length - textStart;
            if (wordLen > 0)
            {
                words.Add(new ReadingWordSpan(textStart, wordLen, wordPdfStart, i - wordPdfStart, MergeAdjacentRects(wordRects)));
            }
        }

        string text = sb.ToString().Trim();
        if (string.IsNullOrWhiteSpace(text))
        {
            return;
        }

        output.Add(new ReadingParagraph(
            globalParaIndex++,
            layout.PageIndex,
            text,
            words,
            MergeAdjacentRects(paraRects)));
    }

    private static IReadOnlyList<PdfRect> MergeAdjacentRects(List<PdfRect> rects)
    {
        if (rects.Count <= 1)
        {
            return rects;
        }

        var merged = new List<PdfRect>();
        PdfRect current = rects[0];
        for (int i = 1; i < rects.Count; i++)
        {
            PdfRect next = rects[i];
            bool sameLine = Math.Abs((current.Top + current.Bottom) / 2.0 - (next.Top + next.Bottom) / 2.0) <
                            Math.Max(4.0, current.Height * 0.6);
            bool closeHorizontally = next.MinX - current.MaxX < Math.Max(8.0, current.Height);

            if (sameLine && closeHorizontally)
            {
                current = new PdfRect(
                    Math.Min(current.MinX, next.MinX),
                    Math.Max(current.MaxY, next.MaxY),
                    Math.Max(current.MaxX, next.MaxX),
                    Math.Min(current.MinY, next.MinY));
            }
            else
            {
                merged.Add(current);
                current = next;
            }
        }
        merged.Add(current);
        return merged;
    }
}
