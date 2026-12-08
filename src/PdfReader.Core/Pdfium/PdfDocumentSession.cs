using PdfReader.Core.Models;
using System.Runtime.InteropServices;
using System.Text;

namespace PdfReader.Core.Pdfium;

public sealed class PdfPasswordRequiredException : Exception
{
    public PdfPasswordRequiredException()
        : base("A password is required to open this PDF document.")
    {
    }
}

public sealed record RenderedPageBuffer(
    int PageIndex,
    int PixelWidth,
    int PixelHeight,
    byte[] BgraPixels);

public sealed record PdfLinkTarget(
    string? Uri,
    int? DestinationPageIndex,
    PdfRect Bounds);

/// <summary>
/// Owns an in-memory PDFium document handle, its unmanaged file byte buffer, form host,
/// and dedicated single-thread executor. Loading from memory avoids file locks so in-place
/// saving (Ctrl+S) works cleanly.
/// </summary>
public sealed class PdfDocumentSession : IDisposable
{
    private readonly PdfiumExecutor _executor;
    private byte[] _rawFileBytes;
    private IntPtr _unmanagedDocBytes;
    private IntPtr _document;
    private PdfFormHost? _formHost;
    private readonly Dictionary<int, IntPtr> _formPageCache = new();
    private readonly object _hiddenAnnotGate = new();
    private readonly Dictionary<int, HashSet<int>> _hiddenNativeAnnots = new();
    private bool _disposed;

    public void SetHiddenNativeAnnotations(int pageIndex, IEnumerable<int> nativeAnnotIndices)
    {
        lock (_hiddenAnnotGate)
        {
            var set = new HashSet<int>(nativeAnnotIndices);
            if (set.Count == 0)
            {
                _hiddenNativeAnnots.Remove(pageIndex);
            }
            else
            {
                _hiddenNativeAnnots[pageIndex] = set;
            }
        }
    }

    public void ClearHiddenNativeAnnotations()
    {
        lock (_hiddenAnnotGate)
        {
            _hiddenNativeAnnots.Clear();
        }
    }

    public string FilePath { get; private set; }
    public string? Password { get; }
    public int PageCount { get; private set; }
    public DocumentPermissions Permissions { get; private set; }
    public IReadOnlyList<PdfPageInfo> Pages { get; private set; }
    public IReadOnlyList<BookmarkItem> Bookmarks { get; private set; }

    public byte[] RawFileBytesSnapshot => _rawFileBytes;

    private PdfDocumentSession(
        PdfiumExecutor executor,
        byte[] rawFileBytes,
        IntPtr unmanagedDocBytes,
        IntPtr document,
        string filePath,
        string? password)
    {
        _executor = executor;
        _rawFileBytes = rawFileBytes;
        _unmanagedDocBytes = unmanagedDocBytes;
        _document = document;
        FilePath = filePath;
        Password = password;
        Pages = Array.Empty<PdfPageInfo>();
        Bookmarks = Array.Empty<BookmarkItem>();
        Permissions = DocumentPermissions.Unrestricted;
    }

    public static async Task<PdfDocumentSession> OpenAsync(
        byte[] fileBytes,
        string filePath,
        string? password = null,
        CancellationToken cancellationToken = default,
        PdfDocumentIndex? cachedIndex = null)
    {
        PdfiumLibrary.EnsureInitialized();
        var executor = new PdfiumExecutor($"Pdfium-{Path.GetFileName(filePath)}");

        try
        {
            return await executor.RunAsync(
                () => OpenSessionCore(executor, fileBytes, filePath, password, cachedIndex),
                PdfWorkPriority.High,
                cancellationToken);
        }
        catch
        {
            executor.Dispose();
            throw;
        }
    }

    private static unsafe PdfDocumentSession OpenSessionCore(
        PdfiumExecutor executor,
        byte[] fileBytes,
        string filePath,
        string? password,
        PdfDocumentIndex? cachedIndex)
    {
        IntPtr unmanagedBytes = (IntPtr)NativeMemory.Alloc((nuint)fileBytes.Length);
        Marshal.Copy(fileBytes, 0, unmanagedBytes, fileBytes.Length);

        IntPtr doc = PdfiumNative.FPDF_LoadMemDocument(unmanagedBytes, fileBytes.Length, password);
        if (doc == IntPtr.Zero)
        {
            uint err = PdfiumNative.FPDF_GetLastError();
            NativeMemory.Free((void*)unmanagedBytes);
            if (err == (uint)FpdfError.Password)
            {
                throw new PdfPasswordRequiredException();
            }

            throw new InvalidOperationException($"Failed to open PDF document (PDFium error {(FpdfError)err}).");
        }

        var session = new PdfDocumentSession(executor, fileBytes, unmanagedBytes, doc, filePath, password);
        session.InitializeMetadataAndPages(cachedIndex);
        return session;
    }

    private unsafe void InitializeMetadataAndPages(PdfDocumentIndex? cachedIndex = null)
    {
        _formHost = new PdfFormHost(
            _document,
            pageIndex =>
            {
                if (_formPageCache.TryGetValue(pageIndex, out IntPtr cached))
                {
                    return cached;
                }
                return IntPtr.Zero;
            },
            _ => 0);

        int secRev = PdfiumNative.FPDF_GetSecurityHandlerRevision(_document);
        uint permFlags = PdfiumNative.FPDF_GetDocPermissions(_document);
        Permissions = DocumentPermissions.FromRawFlags(permFlags, secRev);

        PageCount = PdfiumNative.FPDF_GetPageCount(_document);

        // Fast-path: reuse validated cached page dimensions/transforms & bookmarks to open large books in milliseconds
        if (cachedIndex is not null &&
            cachedIndex.PageCount == PageCount &&
            cachedIndex.Pages.Count == PageCount)
        {
            Pages = cachedIndex.Pages;
            Bookmarks = cachedIndex.Bookmarks;
            return;
        }

        var pageInfos = new List<PdfPageInfo>(PageCount);

        for (int i = 0; i < PageCount; i++)
        {
            IntPtr page = PdfiumNative.FPDF_LoadPage(_document, i);
            if (page == IntPtr.Zero)
            {
                pageInfos.Add(new PdfPageInfo(i, 612, 792, 0));
                continue;
            }

            try
            {
                double w = PdfiumNative.FPDF_GetPageWidthF(page);
                double h = PdfiumNative.FPDF_GetPageHeightF(page);
                int baseRot = PdfiumNative.FPDFPage_GetRotation(page) * 90;

                // Sample exact PageToDevice affine transform at 1000x resolution
                const int scale = 1000;
                int sizeX = Math.Max(1, (int)Math.Round(w * scale));
                int sizeY = Math.Max(1, (int)Math.Round(h * scale));
                int ox = 0, oy = 0, px = 0, py = 0, qx = 0, qy = 0;
                PdfiumNative.FPDF_PageToDevice(page, 0, 0, sizeX, sizeY, 0, 0.0, 0.0, &ox, &oy);
                PdfiumNative.FPDF_PageToDevice(page, 0, 0, sizeX, sizeY, 0, 100.0, 0.0, &px, &py);
                PdfiumNative.FPDF_PageToDevice(page, 0, 0, sizeX, sizeY, 0, 0.0, 100.0, &qx, &qy);

                double originX = ox / (double)scale;
                double originY = oy / (double)scale;
                double axisXx = (px - ox) / (100.0 * scale);
                double axisXy = (py - oy) / (100.0 * scale);
                double axisYx = (qx - ox) / (100.0 * scale);
                double axisYy = (qy - oy) / (100.0 * scale);

                pageInfos.Add(new PdfPageInfo(i, w, h, baseRot, originX, originY, axisXx, axisXy, axisYx, axisYy));
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }
        }

        Pages = pageInfos;

        var visited = new HashSet<IntPtr>();
        Bookmarks = ReadBookmarksRecursive(IntPtr.Zero, visited, depth: 0);
    }

    private List<BookmarkItem> ReadBookmarksRecursive(IntPtr parentBookmark, HashSet<IntPtr> visited, int depth)
    {
        var items = new List<BookmarkItem>();
        if (depth > 32)
        {
            return items;
        }

        IntPtr current = PdfiumNative.FPDFBookmark_GetFirstChild(_document, parentBookmark);
        while (current != IntPtr.Zero && visited.Add(current))
        {
            string title = ReadBookmarkTitle(current);
            (int? pageIdx, double? targetY) = ResolveBookmarkDestination(current);

            var item = new BookmarkItem
            {
                Title = string.IsNullOrWhiteSpace(title) ? "Untitled" : title,
                TargetPageIndex = pageIdx,
                TargetY = targetY
            };
            item.Children.AddRange(ReadBookmarksRecursive(current, visited, depth + 1));
            items.Add(item);

            current = PdfiumNative.FPDFBookmark_GetNextSibling(_document, current);
        }

        return items;
    }

    private unsafe string ReadBookmarkTitle(IntPtr bookmark)
    {
        uint bytesNeeded = PdfiumNative.FPDFBookmark_GetTitle(bookmark, null, 0);
        if (bytesNeeded <= 2)
        {
            return string.Empty;
        }

        byte[] buffer = new byte[bytesNeeded];
        fixed (byte* ptr = buffer)
        {
            PdfiumNative.FPDFBookmark_GetTitle(bookmark, ptr, bytesNeeded);
        }

        return Encoding.Unicode.GetString(buffer, 0, (int)bytesNeeded).TrimEnd('\0');
    }

    private unsafe (int? PageIndex, double? TargetY) ResolveBookmarkDestination(IntPtr bookmark)
    {
        IntPtr dest = PdfiumNative.FPDFBookmark_GetDest(_document, bookmark);
        if (dest == IntPtr.Zero)
        {
            IntPtr action = PdfiumNative.FPDFBookmark_GetAction(bookmark);
            if (action != IntPtr.Zero && PdfiumNative.FPDFAction_GetType(action) == (uint)FpdfActionType.GoTo)
            {
                dest = PdfiumNative.FPDFAction_GetDest(_document, action);
            }
        }

        if (dest == IntPtr.Zero)
        {
            return (null, null);
        }

        int pageIdx = PdfiumNative.FPDFDest_GetDestPageIndex(_document, dest);
        if (pageIdx < 0 || pageIdx >= PageCount)
        {
            return (null, null);
        }

        int hasX = 0, hasY = 0, hasZoom = 0;
        float x = 0, y = 0, zoom = 0;
        double? targetY = PdfiumNative.FPDFDest_GetLocationInPage(dest, &hasX, &hasY, &hasZoom, &x, &y, &zoom) != 0 && hasY != 0
            ? y
            : null;

        return (pageIdx, targetY);
    }

    public Task<T> ExecuteAsync<T>(
        Func<IntPtr, IntPtr, T> work,
        PdfWorkPriority priority = PdfWorkPriority.Normal,
        CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        return _executor.RunAsync(
            () => work(_document, _formHost?.FormHandle ?? IntPtr.Zero),
            priority,
            cancellationToken);
    }

    public unsafe Task<RenderedPageBuffer> RenderPageAsync(
        int pageIndex,
        double scale,
        int rotationDeltaDegrees,
        bool darkModeInversion,
        bool includeAnnotations = true,
        bool forPrinting = false,
        PdfWorkPriority priority = PdfWorkPriority.High,
        CancellationToken cancellationToken = default)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        return _executor.RunAsync(() =>
        {
            cancellationToken.ThrowIfCancellationRequested();

            if (pageIndex < 0 || pageIndex >= PageCount)
            {
                throw new ArgumentOutOfRangeException(nameof(pageIndex));
            }

            PdfPageInfo info = Pages[pageIndex];
            PdfSize rotatedSize = info.GetRotatedSize(rotationDeltaDegrees);
            int pixelWidth = Math.Clamp((int)Math.Ceiling(rotatedSize.Width * scale), 1, 8192);
            int pixelHeight = Math.Clamp((int)Math.Ceiling(rotatedSize.Height * scale), 1, 8192);
            int rotSteps = PdfPageInfo.NormalizeDelta(rotationDeltaDegrees) / 90;

            IntPtr page = PdfiumNative.FPDF_LoadPage(_document, pageIndex);
            if (page == IntPtr.Zero)
            {
                throw new InvalidOperationException($"Unable to load page {pageIndex}.");
            }

            try
            {
                if (_formHost is not null)
                {
                    _formPageCache[pageIndex] = page;
                    PdfiumNative.FORM_OnAfterLoadPage(page, _formHost.FormHandle);
                }

                // Temporarily hide saved annotations that the user has deleted or edited in memory
                // so they disappear live from the rendered page before Ctrl+S.
                int[]? hiddenIndices = null;
                if (includeAnnotations)
                {
                    lock (_hiddenAnnotGate)
                    {
                        if (_hiddenNativeAnnots.TryGetValue(pageIndex, out HashSet<int>? set) && set.Count > 0)
                        {
                            hiddenIndices = set.ToArray();
                        }
                    }
                }

                List<(IntPtr Annot, int OriginalFlags)>? temporarilyHidden = null;
                if (hiddenIndices is { Length: > 0 })
                {
                    int annotCount = PdfiumNative.FPDFPage_GetAnnotCount(page);
                    temporarilyHidden = new List<(IntPtr, int)>(hiddenIndices.Length);
                    foreach (int idx in hiddenIndices)
                    {
                        if (idx < 0 || idx >= annotCount)
                        {
                            continue;
                        }

                        IntPtr hiddenAnnot = PdfiumNative.FPDFPage_GetAnnot(page, idx);
                        if (hiddenAnnot == IntPtr.Zero)
                        {
                            continue;
                        }

                        int origFlags = PdfiumNative.FPDFAnnot_GetFlags(hiddenAnnot);
                        PdfiumNative.FPDFAnnot_SetFlags(
                            hiddenAnnot,
                            origFlags | (int)(FpdfAnnotFlags.Hidden | FpdfAnnotFlags.NoView));
                        temporarilyHidden.Add((hiddenAnnot, origFlags));
                    }
                }

                try
                {
                    byte[] pixels = new byte[pixelWidth * pixelHeight * 4];
                    int stride = pixelWidth * 4;

                    fixed (byte* pixelPtr = pixels)
                    {
                        IntPtr bitmap = PdfiumNative.FPDFBitmap_CreateEx(
                            pixelWidth,
                            pixelHeight,
                            (int)FpdfBitmapFormat.Bgra,
                            (IntPtr)pixelPtr,
                            stride);

                        if (bitmap == IntPtr.Zero)
                        {
                            throw new OutOfMemoryException("PDFium bitmap allocation failed.");
                        }

                        try
                        {
                            PdfiumNative.FPDFBitmap_FillRect(bitmap, 0, 0, pixelWidth, pixelHeight, 0xFFFFFFFF);

                            var flags = forPrinting ? FpdfRenderFlags.Printing : FpdfRenderFlags.LcdText;
                            if (includeAnnotations)
                            {
                                flags |= FpdfRenderFlags.Annot;
                            }

                            PdfiumNative.FPDF_RenderPageBitmap(
                                bitmap,
                                page,
                                0,
                                0,
                                pixelWidth,
                                pixelHeight,
                                rotSteps,
                                (int)flags);

                            if (includeAnnotations && _formHost is not null)
                            {
                                PdfiumNative.FPDF_FFLDraw(
                                    _formHost.FormHandle,
                                    bitmap,
                                    page,
                                    0,
                                    0,
                                    pixelWidth,
                                    pixelHeight,
                                    rotSteps,
                                    (int)flags);
                            }
                        }
                        finally
                        {
                            PdfiumNative.FPDFBitmap_Destroy(bitmap);
                        }
                    }

                    if (darkModeInversion)
                    {
                        ApplyDarkModeInversion(pixels);
                    }

                    return new RenderedPageBuffer(pageIndex, pixelWidth, pixelHeight, pixels);
                }
                finally
                {
                    if (temporarilyHidden is not null)
                    {
                        foreach ((IntPtr hiddenAnnot, int origFlags) in temporarilyHidden)
                        {
                            PdfiumNative.FPDFAnnot_SetFlags(hiddenAnnot, origFlags);
                            PdfiumNative.FPDFPage_CloseAnnot(hiddenAnnot);
                        }
                    }
                }
            }
            finally
            {
                if (_formHost is not null)
                {
                    PdfiumNative.FORM_OnBeforeClosePage(page, _formHost.FormHandle);
                    _formPageCache.Remove(pageIndex);
                }
                PdfiumNative.FPDF_ClosePage(page);
            }
        }, priority, cancellationToken);
    }

    public static unsafe void ApplyDarkModeInversion(byte[] bgraPixels)
    {
        // Hue-preserving lightness inversion (similar to Edge Dark Reading mode):
        // Reflects luminance around midpoint while keeping chroma and mapping pure white -> #1B1B1B.
        fixed (byte* p = bgraPixels)
        {
            int count = bgraPixels.Length;
            for (int i = 0; i < count; i += 4)
            {
                byte b = p[i];
                byte g = p[i + 1];
                byte r = p[i + 2];

                int min = Math.Min(r, Math.Min(g, b));
                int max = Math.Max(r, Math.Max(g, b));

                // Invert brightness range [min + max] while preserving chroma difference (r-min, g-min, b-min)
                int newSum = 510 - (min + max);
                int chromaR = r - min;
                int chromaG = g - min;
                int chromaB = b - min;

                int nr = Math.Clamp((newSum - (max - min)) / 2 + chromaR, 24, 238);
                int ng = Math.Clamp((newSum - (max - min)) / 2 + chromaG, 24, 238);
                int nb = Math.Clamp((newSum - (max - min)) / 2 + chromaB, 24, 238);

                p[i] = (byte)nb;
                p[i + 1] = (byte)ng;
                p[i + 2] = (byte)nr;
            }
        }
    }

    public unsafe Task<string> ExtractPagePlainTextAsync(
        int pageIndex,
        PdfWorkPriority priority = PdfWorkPriority.Low,
        CancellationToken ct = default)
    {
        return ExecuteAsync((doc, _) =>
        {
            ct.ThrowIfCancellationRequested();
            if (pageIndex < 0 || pageIndex >= PageCount)
            {
                return string.Empty;
            }

            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return string.Empty;
            }

            try
            {
                IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                if (textPage == IntPtr.Zero)
                {
                    return string.Empty;
                }

                try
                {
                    int charCount = PdfiumNative.FPDFText_CountChars(textPage);
                    if (charCount <= 0)
                    {
                        return string.Empty;
                    }

                    ushort[] buf = new ushort[charCount + 1];
                    fixed (ushort* ptr = buf)
                    {
                        PdfiumNative.FPDFText_GetText(textPage, 0, charCount, ptr);
                    }

                    return Encoding.Unicode.GetString(MemoryMarshal.AsBytes(buf.AsSpan(0, charCount))).TrimEnd('\0');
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
        }, priority, ct);
    }

    public unsafe Task<List<PdfAnnotationModel>> GetAnnotationsAsync(int pageIndex, CancellationToken ct = default)
    {
        return ExecuteAsync((doc, formHandle) =>
        {
            var result = new List<PdfAnnotationModel>();
            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return result;
            }

            try
            {
                int count = PdfiumNative.FPDFPage_GetAnnotCount(page);
                for (int i = 0; i < count; i++)
                {
                    IntPtr annot = PdfiumNative.FPDFPage_GetAnnot(page, i);
                    if (annot == IntPtr.Zero)
                    {
                        continue;
                    }

                    try
                    {
                        var subtype = (FpdfAnnotSubtype)PdfiumNative.FPDFAnnot_GetSubtype(annot);
                        switch (subtype)
                        {
                            case FpdfAnnotSubtype.Highlight:
                            {
                                var quads = new List<PdfRect>();
                                nuint qCount = PdfiumNative.FPDFAnnot_CountAttachmentPoints(annot);
                                for (nuint q = 0; q < qCount; q++)
                                {
                                    FS_QUADPOINTSF qp;
                                    if (PdfiumNative.FPDFAnnot_GetAttachmentPoints(annot, q, &qp) != 0)
                                    {
                                        float minX = Math.Min(Math.Min(qp.X1, qp.X2), Math.Min(qp.X3, qp.X4));
                                        float maxX = Math.Max(Math.Max(qp.X1, qp.X2), Math.Max(qp.X3, qp.X4));
                                        float minY = Math.Min(Math.Min(qp.Y1, qp.Y2), Math.Min(qp.Y3, qp.Y4));
                                        float maxY = Math.Max(Math.Max(qp.Y1, qp.Y2), Math.Max(qp.Y3, qp.Y4));
                                        quads.Add(new PdfRect(minX, maxY, maxX, minY));
                                    }
                                }

                                if (quads.Count == 0)
                                {
                                    FS_RECTF rect;
                                    if (PdfiumNative.FPDFAnnot_GetRect(annot, &rect) != 0)
                                    {
                                        quads.Add(new PdfRect(rect.Left, rect.Top, rect.Right, rect.Bottom));
                                    }
                                }

                                PdfAnnotationColor color = ReadAnnotColor(annot, PdfAnnotationColor.Yellow);
                                string comment = ReadAnnotString(annot, "Contents");
                                float ca = 0.45f;
                                if (PdfiumNative.FPDFAnnot_GetNumberValue(annot, "CA", &ca) == 0)
                                {
                                    ca = color.A / 255f;
                                }

                                result.Add(new HighlightAnnotationModel
                                {
                                    PageIndex = pageIndex,
                                    NativeAnnotIndex = i,
                                    IsNew = false,
                                    QuadRects = quads,
                                    Color = new PdfAnnotationColor(255, color.R, color.G, color.B),
                                    Opacity = Math.Clamp(ca, 0.2, 0.9),
                                    LinkedComment = string.IsNullOrWhiteSpace(comment) ? null : comment,
                                    Author = ReadAnnotString(annot, "T")
                                });
                                break;
                            }

                            case FpdfAnnotSubtype.Ink:
                            {
                                uint pathCount = PdfiumNative.FPDFAnnot_GetInkListCount(annot);
                                var strokes = new List<List<InkStrokePoint>>();
                                for (uint pIdx = 0; pIdx < pathCount; pIdx++)
                                {
                                    uint ptCount = PdfiumNative.FPDFAnnot_GetInkListPath(annot, pIdx, null, 0);
                                    if (ptCount == 0)
                                    {
                                        continue;
                                    }

                                    var buffer = new FS_POINTF[ptCount];
                                    fixed (FS_POINTF* bp = buffer)
                                    {
                                        PdfiumNative.FPDFAnnot_GetInkListPath(annot, pIdx, bp, ptCount);
                                    }

                                    var pts = new List<InkStrokePoint>((int)ptCount);
                                    foreach (FS_POINTF pt in buffer)
                                    {
                                        pts.Add(new InkStrokePoint(pt.X, pt.Y, 0.5f));
                                    }
                                    strokes.Add(pts);
                                }

                                float hr = 0, vr = 0, bw = 3f;
                                PdfiumNative.FPDFAnnot_GetBorder(annot, &hr, &vr, &bw);
                                PdfAnnotationColor color = ReadAnnotColor(annot, PdfAnnotationColor.InkBlue);
                                float inkCa = color.A / 255f;
                                if (PdfiumNative.FPDFAnnot_GetNumberValue(annot, "CA", &inkCa) != 0)
                                {
                                    color = new PdfAnnotationColor((byte)Math.Clamp(Math.Round(inkCa * 255f), 20, 255), color.R, color.G, color.B);
                                }

                                string subj = ReadAnnotString(annot, "Subj");
                                if (string.Equals(subj, "Arrow", StringComparison.OrdinalIgnoreCase) &&
                                    strokes.Count >= 1 && strokes[0].Count >= 2)
                                {
                                    result.Add(new ShapeAnnotationModel
                                    {
                                        PageIndex = pageIndex,
                                        NativeAnnotIndex = i,
                                        IsNew = false,
                                        Kind = PdfShapeKind.Arrow,
                                        StartPoint = new PdfPoint(strokes[0][0].X, strokes[0][0].Y),
                                        EndPoint = new PdfPoint(strokes[0][^1].X, strokes[0][^1].Y),
                                        StrokeColor = new PdfAnnotationColor(255, color.R, color.G, color.B),
                                        StrokeWidth = bw > 0.2f ? bw : 2.5,
                                        Opacity = Math.Clamp(color.A / 255.0, 0.2, 1.0),
                                        Author = ReadAnnotString(annot, "T")
                                    });
                                }
                                else if (strokes.Count > 0)
                                {
                                    result.Add(new InkAnnotationModel
                                    {
                                        PageIndex = pageIndex,
                                        NativeAnnotIndex = i,
                                        IsNew = false,
                                        Strokes = strokes,
                                        Color = color,
                                        StrokeWidth = bw > 0.2f ? bw : 3.0,
                                        Author = ReadAnnotString(annot, "T")
                                    });
                                }
                                break;
                            }

                            case FpdfAnnotSubtype.Square:
                            case FpdfAnnotSubtype.Circle:
                            {
                                FS_RECTF rect;
                                PdfiumNative.FPDFAnnot_GetRect(annot, &rect);
                                float hr = 0, vr = 0, bw = 2.5f;
                                PdfiumNative.FPDFAnnot_GetBorder(annot, &hr, &vr, &bw);
                                PdfAnnotationColor strokeColor = ReadAnnotColor(annot, PdfAnnotationColor.InkRed);
                                float ca = strokeColor.A / 255f;
                                PdfiumNative.FPDFAnnot_GetNumberValue(annot, "CA", &ca);

                                PdfAnnotationColor? fillColor = null;
                                uint fr = 0, fg = 0, fb = 0, fa = 0;
                                if (PdfiumNative.FPDFAnnot_GetColor(annot, (int)FpdfAnnotColorType.InteriorColor, &fr, &fg, &fb, &fa) != 0 && fa > 0)
                                {
                                    fillColor = new PdfAnnotationColor((byte)fa, (byte)fr, (byte)fg, (byte)fb);
                                }

                                result.Add(new ShapeAnnotationModel
                                {
                                    PageIndex = pageIndex,
                                    NativeAnnotIndex = i,
                                    IsNew = false,
                                    Kind = subtype == FpdfAnnotSubtype.Circle ? PdfShapeKind.Ellipse : PdfShapeKind.Rectangle,
                                    StartPoint = new PdfPoint(rect.Left, rect.Top),
                                    EndPoint = new PdfPoint(rect.Right, rect.Bottom),
                                    StrokeColor = new PdfAnnotationColor(255, strokeColor.R, strokeColor.G, strokeColor.B),
                                    FillColor = fillColor,
                                    StrokeWidth = bw > 0.2f ? bw : 2.5,
                                    Opacity = Math.Clamp(ca, 0.2, 1.0),
                                    Author = ReadAnnotString(annot, "T")
                                });
                                break;
                            }

                            case FpdfAnnotSubtype.FreeText:
                            {
                                FS_RECTF rect;
                                PdfiumNative.FPDFAnnot_GetRect(annot, &rect);
                                string text = ReadAnnotString(annot, "Contents");
                                float fontSize = 14f;
                                if (formHandle != IntPtr.Zero)
                                {
                                    PdfiumNative.FPDFAnnot_GetFontSize(formHandle, annot, &fontSize);
                                }

                                uint r = 27, g = 27, b = 27;
                                if (formHandle == IntPtr.Zero || PdfiumNative.FPDFAnnot_GetFontColor(formHandle, annot, &r, &g, &b) == 0)
                                {
                                    PdfAnnotationColor fallback = ReadAnnotColor(annot, PdfAnnotationColor.InkBlack);
                                    r = fallback.R;
                                    g = fallback.G;
                                    b = fallback.B;
                                }

                                result.Add(new FreeTextAnnotationModel
                                {
                                    PageIndex = pageIndex,
                                    NativeAnnotIndex = i,
                                    IsNew = false,
                                    Bounds = new PdfRect(rect.Left, rect.Top, rect.Right, rect.Bottom),
                                    Text = text,
                                    FontSize = fontSize > 4 ? fontSize : 14.0,
                                    TextColor = new PdfAnnotationColor(255, (byte)r, (byte)g, (byte)b),
                                    Author = ReadAnnotString(annot, "T")
                                });
                                break;
                            }

                            case FpdfAnnotSubtype.Text:
                            {
                                FS_RECTF rect;
                                PdfiumNative.FPDFAnnot_GetRect(annot, &rect);
                                result.Add(new StickyNoteAnnotationModel
                                {
                                    PageIndex = pageIndex,
                                    NativeAnnotIndex = i,
                                    IsNew = false,
                                    X = (rect.Left + rect.Right) / 2.0,
                                    Y = (rect.Top + rect.Bottom) / 2.0,
                                    Text = ReadAnnotString(annot, "Contents"),
                                    Color = ReadAnnotColor(annot, PdfAnnotationColor.Yellow),
                                    Author = ReadAnnotString(annot, "T")
                                });
                                break;
                            }

                            case FpdfAnnotSubtype.Stamp:
                            {
                                FS_RECTF rect;
                                PdfiumNative.FPDFAnnot_GetRect(annot, &rect);
                                var bounds = new PdfRect(rect.Left, rect.Top, rect.Right, rect.Bottom);

                                if (TryExtractStampImage(doc, page, annot, out byte[]? bgraPixels, out int imgW, out int imgH) &&
                                    bgraPixels is not null && imgW > 0 && imgH > 0)
                                {
                                    result.Add(new ImageAnnotationModel
                                    {
                                        PageIndex = pageIndex,
                                        NativeAnnotIndex = i,
                                        IsNew = false,
                                        Bounds = bounds,
                                        BgraPixels = bgraPixels,
                                        PixelWidth = imgW,
                                        PixelHeight = imgH,
                                        Opacity = 1.0,
                                        Author = ReadAnnotString(annot, "T")
                                    });
                                }
                                else
                                {
                                    result.Add(new GenericAnnotationModel
                                    {
                                        PageIndex = pageIndex,
                                        NativeAnnotIndex = i,
                                        IsNew = false,
                                        Bounds = bounds,
                                        SubtypeName = "Stamp",
                                        Author = ReadAnnotString(annot, "T")
                                    });
                                }
                                break;
                            }

                            case FpdfAnnotSubtype.Underline:
                            case FpdfAnnotSubtype.Strikeout:
                            case FpdfAnnotSubtype.Squiggly:
                            case FpdfAnnotSubtype.Line:
                            case FpdfAnnotSubtype.Polygon:
                            case FpdfAnnotSubtype.Polyline:
                            case FpdfAnnotSubtype.Caret:
                            case FpdfAnnotSubtype.Redact:
                            {
                                FS_RECTF rect;
                                if (PdfiumNative.FPDFAnnot_GetRect(annot, &rect) != 0)
                                {
                                    result.Add(new GenericAnnotationModel
                                    {
                                        PageIndex = pageIndex,
                                        NativeAnnotIndex = i,
                                        IsNew = false,
                                        Bounds = new PdfRect(rect.Left, rect.Top, rect.Right, rect.Bottom),
                                        SubtypeName = subtype.ToString(),
                                        Author = ReadAnnotString(annot, "T")
                                    });
                                }
                                break;
                            }
                        }
                    }
                    finally
                    {
                        PdfiumNative.FPDFPage_CloseAnnot(annot);
                    }
                }
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }

            return result;
        }, PdfWorkPriority.Normal, ct);
    }

    public unsafe Task<List<PdfFormFieldModel>> GetFormFieldsAsync(int pageIndex, CancellationToken ct = default)
    {
        return ExecuteAsync((doc, formHandle) =>
        {
            var fields = new List<PdfFormFieldModel>();
            if (formHandle == IntPtr.Zero)
            {
                return fields;
            }

            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return fields;
            }

            try
            {
                _formPageCache[pageIndex] = page;
                PdfiumNative.FORM_OnAfterLoadPage(page, formHandle);

                int count = PdfiumNative.FPDFPage_GetAnnotCount(page);
                int tabIndex = 0;

                for (int i = 0; i < count; i++)
                {
                    IntPtr annot = PdfiumNative.FPDFPage_GetAnnot(page, i);
                    if (annot == IntPtr.Zero)
                    {
                        continue;
                    }

                    try
                    {
                        if ((FpdfAnnotSubtype)PdfiumNative.FPDFAnnot_GetSubtype(annot) != FpdfAnnotSubtype.Widget)
                        {
                            continue;
                        }

                        var nativeType = (FpdfFormFieldTypeNative)PdfiumNative.FPDFAnnot_GetFormFieldType(formHandle, annot);
                        PdfFormFieldType fieldType = nativeType switch
                        {
                            FpdfFormFieldTypeNative.PushButton => PdfFormFieldType.PushButton,
                            FpdfFormFieldTypeNative.CheckBox => PdfFormFieldType.CheckBox,
                            FpdfFormFieldTypeNative.RadioButton => PdfFormFieldType.RadioButton,
                            FpdfFormFieldTypeNative.ComboBox => PdfFormFieldType.ComboBox,
                            FpdfFormFieldTypeNative.ListBox => PdfFormFieldType.ListBox,
                            FpdfFormFieldTypeNative.TextField => PdfFormFieldType.TextField,
                            FpdfFormFieldTypeNative.Signature => PdfFormFieldType.Signature,
                            _ => PdfFormFieldType.Unknown
                        };

                        if (fieldType == PdfFormFieldType.Unknown)
                        {
                            continue;
                        }

                        FS_RECTF rect;
                        PdfiumNative.FPDFAnnot_GetRect(annot, &rect);

                        var flags = (FpdfFormFieldFlagsNative)PdfiumNative.FPDFAnnot_GetFormFieldFlags(formHandle, annot);
                        string name = ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetFormFieldName(formHandle, annot, buf, len));
                        string altName = ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetFormFieldAlternateName(formHandle, annot, buf, len));
                        string value = ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetFormFieldValue(formHandle, annot, buf, len));
                        string exportValue = ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetFormFieldExportValue(formHandle, annot, buf, len));
                        bool isChecked = PdfiumNative.FPDFAnnot_IsChecked(formHandle, annot) != 0;

                        var options = new List<string>();
                        int selectedOpt = -1;
                        if (fieldType is PdfFormFieldType.ComboBox or PdfFormFieldType.ListBox)
                        {
                            int optCount = PdfiumNative.FPDFAnnot_GetOptionCount(formHandle, annot);
                            for (int o = 0; o < optCount; o++)
                            {
                                string label = ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetOptionLabel(formHandle, annot, o, buf, len));
                                options.Add(label);
                                if (selectedOpt < 0 && PdfiumNative.FPDFAnnot_IsOptionSelected(formHandle, annot, o) != 0)
                                {
                                    selectedOpt = o;
                                }
                            }
                            if (selectedOpt < 0 && !string.IsNullOrEmpty(value))
                            {
                                selectedOpt = options.IndexOf(value);
                            }
                        }

                        fields.Add(new PdfFormFieldModel
                        {
                            PageIndex = pageIndex,
                            AnnotIndex = i,
                            Name = name,
                            AlternateName = string.IsNullOrWhiteSpace(altName) ? null : altName,
                            FieldType = fieldType,
                            Bounds = new PdfRect(rect.Left, rect.Top, rect.Right, rect.Bottom),
                            IsReadOnly = flags.HasFlag(FpdfFormFieldFlagsNative.ReadOnly),
                            IsRequired = flags.HasFlag(FpdfFormFieldFlagsNative.Required),
                            IsMultiline = flags.HasFlag(FpdfFormFieldFlagsNative.TextMultiline),
                            IsPassword = flags.HasFlag(FpdfFormFieldFlagsNative.TextPassword),
                            Value = value,
                            IsChecked = isChecked,
                            ExportValue = string.IsNullOrEmpty(exportValue) ? "Yes" : exportValue,
                            Options = options,
                            SelectedOptionIndex = selectedOpt,
                            TabOrder = tabIndex++
                        });
                    }
                    finally
                    {
                        PdfiumNative.FPDFPage_CloseAnnot(annot);
                    }
                }
            }
            finally
            {
                PdfiumNative.FORM_OnBeforeClosePage(page, formHandle);
                _formPageCache.Remove(pageIndex);
                PdfiumNative.FPDF_ClosePage(page);
            }

            return fields;
        }, PdfWorkPriority.Normal, ct);
    }

    public unsafe Task<PdfLinkTarget?> HitTestLinkAsync(int pageIndex, double pdfX, double pdfY, CancellationToken ct = default)
    {
        return ExecuteAsync((doc, _) =>
        {
            IntPtr page = PdfiumNative.FPDF_LoadPage(doc, pageIndex);
            if (page == IntPtr.Zero)
            {
                return null;
            }

            try
            {
                IntPtr link = PdfiumNative.FPDFLink_GetLinkAtPoint(page, pdfX, pdfY);
                if (link != IntPtr.Zero)
                {
                    IntPtr dest = PdfiumNative.FPDFLink_GetDest(doc, link);
                    if (dest != IntPtr.Zero)
                    {
                        int p = PdfiumNative.FPDFDest_GetDestPageIndex(doc, dest);
                        if (p >= 0 && p < PageCount)
                        {
                            return new PdfLinkTarget(null, p, default);
                        }
                    }

                    IntPtr action = PdfiumNative.FPDFLink_GetAction(link);
                    if (action != IntPtr.Zero)
                    {
                        uint actionType = PdfiumNative.FPDFAction_GetType(action);
                        if (actionType == (uint)FpdfActionType.Uri)
                        {
                            uint needed = PdfiumNative.FPDFAction_GetURIPath(doc, action, null, 0);
                            if (needed > 1)
                            {
                                byte[] buf = new byte[needed];
                                fixed (byte* bp = buf)
                                {
                                    PdfiumNative.FPDFAction_GetURIPath(doc, action, bp, needed);
                                }
                                string uri = Encoding.UTF8.GetString(buf, 0, (int)needed - 1).TrimEnd('\0');
                                return new PdfLinkTarget(uri, null, default);
                            }
                        }
                        else if (actionType == (uint)FpdfActionType.GoTo)
                        {
                            IntPtr actionDest = PdfiumNative.FPDFAction_GetDest(doc, action);
                            if (actionDest != IntPtr.Zero)
                            {
                                int p = PdfiumNative.FPDFDest_GetDestPageIndex(doc, actionDest);
                                if (p >= 0 && p < PageCount)
                                {
                                    return new PdfLinkTarget(null, p, default);
                                }
                            }
                        }
                    }
                }

                // Fallback: implicit web links detected by FPDFLink_LoadWebLinks
                IntPtr textPage = PdfiumNative.FPDFText_LoadPage(page);
                if (textPage != IntPtr.Zero)
                {
                    try
                    {
                        IntPtr webLinks = PdfiumNative.FPDFLink_LoadWebLinks(textPage);
                        if (webLinks != IntPtr.Zero)
                        {
                            try
                            {
                                int linkCount = PdfiumNative.FPDFLink_CountWebLinks(webLinks);
                                for (int i = 0; i < linkCount; i++)
                                {
                                    int rectCount = PdfiumNative.FPDFLink_CountRects(webLinks, i);
                                    for (int r = 0; r < rectCount; r++)
                                    {
                                        double l = 0, t = 0, ri = 0, b = 0;
                                        if (PdfiumNative.FPDFLink_GetRect(webLinks, i, r, &l, &t, &ri, &b) != 0)
                                        {
                                            var box = new PdfRect(l, t, ri, b);
                                            if (box.Contains(pdfX, pdfY, 2.0))
                                            {
                                                int urlChars = PdfiumNative.FPDFLink_GetURL(webLinks, i, null, 0);
                                                if (urlChars > 1)
                                                {
                                                    ushort[] ubuf = new ushort[urlChars];
                                                    fixed (ushort* up = ubuf)
                                                    {
                                                        PdfiumNative.FPDFLink_GetURL(webLinks, i, up, urlChars);
                                                    }
                                                    string url = new string(Array.ConvertAll(ubuf, c => (char)c)).TrimEnd('\0');
                                                    return new PdfLinkTarget(url, null, box);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            finally
                            {
                                PdfiumNative.FPDFLink_CloseWebLinks(webLinks);
                            }
                        }
                    }
                    finally
                    {
                        PdfiumNative.FPDFText_ClosePage(textPage);
                    }
                }

                return null;
            }
            finally
            {
                PdfiumNative.FPDF_ClosePage(page);
            }
        }, PdfWorkPriority.High, ct);
    }

    internal unsafe void ReplaceBackingBytesAfterSave(byte[] newBytes, string newFilePath)
    {
        // Reload PDFium document handle from newly saved bytes on the worker thread
        IntPtr newUnmanaged = (IntPtr)NativeMemory.Alloc((nuint)newBytes.Length);
        Marshal.Copy(newBytes, 0, newUnmanaged, newBytes.Length);

        IntPtr newDoc = PdfiumNative.FPDF_LoadMemDocument(newUnmanaged, newBytes.Length, Password);
        if (newDoc == IntPtr.Zero)
        {
            NativeMemory.Free((void*)newUnmanaged);
            throw new InvalidOperationException("Failed to reload saved PDF document.");
        }

        _formHost?.Dispose();
        _formHost = null;

        if (_document != IntPtr.Zero)
        {
            PdfiumNative.FPDF_CloseDocument(_document);
        }
        if (_unmanagedDocBytes != IntPtr.Zero)
        {
            NativeMemory.Free((void*)_unmanagedDocBytes);
        }

        _rawFileBytes = newBytes;
        _unmanagedDocBytes = newUnmanaged;
        _document = newDoc;
        FilePath = newFilePath;
        ClearHiddenNativeAnnotations();
        InitializeMetadataAndPages();
    }

    private static unsafe bool TryExtractStampImage(
        IntPtr doc,
        IntPtr page,
        IntPtr annot,
        out byte[]? bgraPixels,
        out int width,
        out int height)
    {
        bgraPixels = null;
        width = 0;
        height = 0;

        int objCount = PdfiumNative.FPDFAnnot_GetObjectCount(annot);
        for (int o = 0; o < objCount; o++)
        {
            IntPtr obj = PdfiumNative.FPDFAnnot_GetObject(annot, o);
            if (obj == IntPtr.Zero)
            {
                continue;
            }

            IntPtr bmp = PdfiumNative.FPDFImageObj_GetRenderedBitmap(doc, page, obj);
            if (bmp == IntPtr.Zero)
            {
                bmp = PdfiumNative.FPDFImageObj_GetBitmap(obj);
            }

            if (bmp == IntPtr.Zero)
            {
                continue;
            }

            try
            {
                int w = PdfiumNative.FPDFBitmap_GetWidth(bmp);
                int h = PdfiumNative.FPDFBitmap_GetHeight(bmp);
                int stride = PdfiumNative.FPDFBitmap_GetStride(bmp);
                var fmt = (FpdfBitmapFormat)PdfiumNative.FPDFBitmap_GetFormat(bmp);
                IntPtr buf = PdfiumNative.FPDFBitmap_GetBuffer(bmp);
                if (w <= 0 || h <= 0 || stride <= 0 || buf == IntPtr.Zero)
                {
                    continue;
                }

                byte[] output = new byte[w * h * 4];
                byte* srcBase = (byte*)buf;
                for (int y = 0; y < h; y++)
                {
                    byte* srcRow = srcBase + (y * stride);
                    int dstRow = y * w * 4;
                    switch (fmt)
                    {
                        case FpdfBitmapFormat.Bgra:
                            for (int x = 0; x < w; x++)
                            {
                                int s = x * 4;
                                int d = dstRow + s;
                                byte a = srcRow[s + 3];
                                if (a == 255)
                                {
                                    output[d] = srcRow[s];
                                    output[d + 1] = srcRow[s + 1];
                                    output[d + 2] = srcRow[s + 2];
                                    output[d + 3] = 255;
                                }
                                else if (a == 0)
                                {
                                    output[d] = 0;
                                    output[d + 1] = 0;
                                    output[d + 2] = 0;
                                    output[d + 3] = 0;
                                }
                                else
                                {
                                    output[d] = (byte)((srcRow[s] * a + 127) / 255);
                                    output[d + 1] = (byte)((srcRow[s + 1] * a + 127) / 255);
                                    output[d + 2] = (byte)((srcRow[s + 2] * a + 127) / 255);
                                    output[d + 3] = a;
                                }
                            }
                            break;

                        case FpdfBitmapFormat.Bgrx:
                            for (int x = 0; x < w; x++)
                            {
                                int s = x * 4;
                                int d = dstRow + s;
                                output[d] = srcRow[s];
                                output[d + 1] = srcRow[s + 1];
                                output[d + 2] = srcRow[s + 2];
                                output[d + 3] = 255;
                            }
                            break;

                        case FpdfBitmapFormat.Bgr:
                            for (int x = 0; x < w; x++)
                            {
                                int s = x * 3;
                                int d = dstRow + (x * 4);
                                output[d] = srcRow[s];
                                output[d + 1] = srcRow[s + 1];
                                output[d + 2] = srcRow[s + 2];
                                output[d + 3] = 255;
                            }
                            break;

                        case FpdfBitmapFormat.Gray:
                            for (int x = 0; x < w; x++)
                            {
                                byte v = srcRow[x];
                                int d = dstRow + (x * 4);
                                output[d] = v;
                                output[d + 1] = v;
                                output[d + 2] = v;
                                output[d + 3] = 255;
                            }
                            break;

                        default:
                            continue;
                    }
                }

                bgraPixels = output;
                width = w;
                height = h;
                return true;
            }
            finally
            {
                PdfiumNative.FPDFBitmap_Destroy(bmp);
            }
        }

        return false;
    }

    private static unsafe PdfAnnotationColor ReadAnnotColor(IntPtr annot, PdfAnnotationColor fallback)
    {
        uint r = 0, g = 0, b = 0, a = 0;
        if (PdfiumNative.FPDFAnnot_GetColor(annot, (int)FpdfAnnotColorType.Color, &r, &g, &b, &a) != 0)
        {
            return new PdfAnnotationColor((byte)a, (byte)r, (byte)g, (byte)b);
        }
        return fallback;
    }

    private static unsafe string ReadAnnotString(IntPtr annot, string key)
    {
        return ReadUtf16Buffer((buf, len) => PdfiumNative.FPDFAnnot_GetStringValue(annot, key, buf, len));
    }

    internal unsafe delegate uint Utf16BufferReader(ushort* buffer, uint length);

    internal static unsafe string ReadUtf16Buffer(Utf16BufferReader reader)
    {
        uint byteCount = reader(null, 0);
        if (byteCount <= 2)
        {
            return string.Empty;
        }

        ushort[] buffer = new ushort[(byteCount + 1) / 2];
        fixed (ushort* ptr = buffer)
        {
            reader(ptr, byteCount);
        }

        return MemoryMarshal.AsBytes(buffer.AsSpan()).ToArray() is byte[] raw
            ? Encoding.Unicode.GetString(raw, 0, Math.Min(raw.Length, (int)byteCount)).TrimEnd('\0')
            : string.Empty;
    }

    public unsafe void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        try
        {
            _executor.RunAsync(() =>
            {
                _formHost?.Dispose();
                _formHost = null;

                if (_document != IntPtr.Zero)
                {
                    PdfiumNative.FPDF_CloseDocument(_document);
                    _document = IntPtr.Zero;
                }

                if (_unmanagedDocBytes != IntPtr.Zero)
                {
                    NativeMemory.Free((void*)_unmanagedDocBytes);
                    _unmanagedDocBytes = IntPtr.Zero;
                }
            }, PdfWorkPriority.High).GetAwaiter().GetResult();
        }
        catch
        {
            // Ensure executor shuts down even on teardown errors
        }
        finally
        {
            _executor.Dispose();
        }
    }
}
