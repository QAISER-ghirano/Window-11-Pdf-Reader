using PdfReader.Core.Models;
using PdfReader.Core.Pdfium;
using System.Runtime.InteropServices;
using System.Text;

namespace PdfReader.Core.Services;

public static unsafe class PdfSearchEngine
{
    public static Task<IReadOnlyList<SearchMatch>> SearchAsync(
        PdfDocumentSession session,
        string query,
        bool matchCase,
        CancellationToken cancellationToken = default,
        IReadOnlyList<string>? indexedPageTexts = null)
    {
        if (string.IsNullOrEmpty(query))
        {
            return Task.FromResult<IReadOnlyList<SearchMatch>>(Array.Empty<SearchMatch>());
        }

        // Pre-filter candidate pages in memory when a document index is available
        List<int>? candidatePages = null;
        if (indexedPageTexts is not null && indexedPageTexts.Count == session.PageCount)
        {
            StringComparison cmp = matchCase ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
            candidatePages = new List<int>();
            for (int p = 0; p < indexedPageTexts.Count; p++)
            {
                if (indexedPageTexts[p].Contains(query, cmp))
                {
                    candidatePages.Add(p);
                }
            }

            if (candidatePages.Count == 0)
            {
                return Task.FromResult<IReadOnlyList<SearchMatch>>(Array.Empty<SearchMatch>());
            }
        }

        return session.ExecuteAsync<IReadOnlyList<SearchMatch>>((doc, _) =>
        {
            var matches = new List<SearchMatch>();
            uint flags = matchCase ? (uint)FpdfSearchFlags.MatchCase : 0;

            IEnumerable<int> pagesToScan = candidatePages is not null
                ? candidatePages
                : Enumerable.Range(0, session.PageCount);

            foreach (int pageIdx in pagesToScan)
            {
                cancellationToken.ThrowIfCancellationRequested();

                IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIdx);
                if (page == IntPtr.Zero)
                {
                    continue;
                }

                try
                {
                    IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                    if (textPage == IntPtr.Zero)
                    {
                        continue;
                    }

                    try
                    {
                        int totalChars = PdfiumNative.FPDFText_CountChars(textPage);
                        IntPtr searchHandle = PdfiumNative.FPDFText_FindStart(textPage, query, flags, 0);
                        if (searchHandle == IntPtr.Zero)
                        {
                            continue;
                        }

                        try
                        {
                            while (PdfiumNative.FPDFText_FindNext(searchHandle) != 0)
                            {
                                cancellationToken.ThrowIfCancellationRequested();

                                int charIdx = PdfiumNative.FPDFText_GetSchResultIndex(searchHandle);
                                int charCount = PdfiumNative.FPDFText_GetSchCount(searchHandle);
                                if (charIdx < 0 || charCount <= 0)
                                {
                                    continue;
                                }

                                var rects = new List<PdfRect>();
                                int rectCount = PdfiumNative.FPDFText_CountRects(textPage, charIdx, charCount);
                                for (int r = 0; r < rectCount; r++)
                                {
                                    double left = 0, top = 0, right = 0, bottom = 0;
                                    if (PdfiumNative.FPDFText_GetRect(textPage, r, &left, &top, &right, &bottom) != 0)
                                    {
                                        rects.Add(new PdfRect(left, top, right, bottom));
                                    }
                                }

                                string snippet = ExtractSnippet(textPage, totalChars, charIdx, charCount);
                                matches.Add(new SearchMatch(pageIdx, charIdx, charCount, snippet, rects));
                            }
                        }
                        finally
                        {
                            PdfiumNative.FPDFText_FindClose(searchHandle);
                        }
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
            }

            return matches;
        }, PdfWorkPriority.Normal, cancellationToken);
    }

    private static string ExtractSnippet(IntPtr textPage, int totalChars, int matchStart, int matchLen)
    {
        int start = Math.Max(0, matchStart - 20);
        int end = Math.Min(totalChars, matchStart + matchLen + 20);
        int count = end - start;
        if (count <= 0)
        {
            return string.Empty;
        }

        ushort[] buf = new ushort[count + 1];
        fixed (ushort* p = buf)
        {
            PdfiumNative.FPDFText_GetText(textPage, start, count, p);
        }

        string raw = Encoding.Unicode.GetString(MemoryMarshal.AsBytes(buf.AsSpan(0, count))).TrimEnd('\0');
        return raw.Replace("\r", " ").Replace("\n", " ").Trim();
    }
}
