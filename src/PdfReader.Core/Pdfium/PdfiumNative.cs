using System.Runtime.InteropServices;

namespace PdfReader.Core.Pdfium;

public static unsafe partial class PdfiumNative
{
    private const string DllName = "pdfium";

    // Library lifecycle
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_InitLibrary();

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_DestroyLibrary();

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDF_GetLastError();

    // Document loading & metadata
    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDF_LoadMemDocument(IntPtr dataBuf, int size, string? password);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_CloseDocument(IntPtr document);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_GetPageCount(IntPtr document);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDF_GetDocPermissions(IntPtr document);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_GetSecurityHandlerRevision(IntPtr document);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDF_GetMetaText(IntPtr document, string tag, void* buffer, uint buflen);

    // Page lifecycle, dimensions, rotation & rendering
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDF_LoadPage(IntPtr document, int pageIndex);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_ClosePage(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial float FPDF_GetPageWidthF(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial float FPDF_GetPageHeightF(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFPage_GetRotation(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFPage_SetRotation(IntPtr page, int rotate);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFPage_GenerateContent(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBitmap_CreateEx(int width, int height, int format, IntPtr firstScan, int stride);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFBitmap_FillRect(IntPtr bitmap, int left, int top, int width, int height, uint color);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFBitmap_Destroy(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFBitmap_GetFormat(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBitmap_GetBuffer(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFBitmap_GetWidth(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFBitmap_GetHeight(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFBitmap_GetStride(IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_RenderPageBitmap(IntPtr bitmap, IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int flags);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_PageToDevice(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, double pageX, double pageY, int* deviceX, int* deviceY);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_DeviceToPage(IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int deviceX, int deviceY, double* pageX, double* pageY);

    // Text extraction, selection & search
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFText_LoadPage(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFText_ClosePage(IntPtr textPage);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_CountChars(IntPtr textPage);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFText_GetUnicode(IntPtr textPage, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetCharBox(IntPtr textPage, int index, double* left, double* right, double* bottom, double* top);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetLooseCharBox(IntPtr textPage, int index, FS_RECTF* rect);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetCharIndexAtPos(IntPtr textPage, double x, double y, double xTolerance, double yTolerance);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetText(IntPtr textPage, int startIndex, int count, ushort* result);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_CountRects(IntPtr textPage, int startIndex, int count);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetRect(IntPtr textPage, int rectIndex, double* left, double* top, double* right, double* bottom);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf16)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFText_FindStart(IntPtr textPage, string findWhat, uint flags, int startIndex);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_FindNext(IntPtr handle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetSchResultIndex(IntPtr handle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFText_GetSchCount(IntPtr handle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFText_FindClose(IntPtr handle);

    // Bookmarks, destinations & links
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBookmark_GetFirstChild(IntPtr document, IntPtr bookmark);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBookmark_GetNextSibling(IntPtr document, IntPtr bookmark);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFBookmark_GetTitle(IntPtr bookmark, void* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBookmark_GetDest(IntPtr document, IntPtr bookmark);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFBookmark_GetAction(IntPtr bookmark);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAction_GetType(IntPtr action);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFAction_GetDest(IntPtr document, IntPtr action);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAction_GetURIPath(IntPtr document, IntPtr action, void* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFDest_GetDestPageIndex(IntPtr document, IntPtr dest);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFDest_GetLocationInPage(IntPtr dest, int* hasX, int* hasY, int* hasZoom, float* x, float* y, float* zoom);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFLink_GetLinkAtPoint(IntPtr page, double x, double y);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFLink_GetDest(IntPtr document, IntPtr link);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFLink_GetAction(IntPtr link);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFLink_LoadWebLinks(IntPtr textPage);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFLink_CountWebLinks(IntPtr linkPage);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFLink_GetURL(IntPtr linkPage, int linkIndex, ushort* buffer, int buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFLink_CountRects(IntPtr linkPage, int linkIndex);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFLink_GetRect(IntPtr linkPage, int linkIndex, int rectIndex, double* left, double* top, double* right, double* bottom);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFLink_CloseWebLinks(IntPtr linkPage);

    // Annotations
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFPage_CreateAnnot(IntPtr page, int subtype);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFPage_GetAnnotCount(IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFPage_GetAnnot(IntPtr page, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFPage_CloseAnnot(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFPage_RemoveAnnot(IntPtr page, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetSubtype(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetColor(IntPtr annot, int type, uint r, uint g, uint b, uint a);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetColor(IntPtr annot, int type, uint* r, uint* g, uint* b, uint* a);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_AppendAttachmentPoints(IntPtr annot, FS_QUADPOINTSF* quadPoints);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial nuint FPDFAnnot_CountAttachmentPoints(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetAttachmentPoints(IntPtr annot, nuint quadIndex, FS_QUADPOINTSF* quadPoints);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetRect(IntPtr annot, FS_RECTF* rect);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetRect(IntPtr annot, FS_RECTF* rect);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_AddInkStroke(IntPtr annot, FS_POINTF* points, nuint pointCount);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_RemoveInkList(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetInkListCount(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetInkListPath(IntPtr annot, uint pathIndex, FS_POINTF* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetBorder(IntPtr annot, float horizontalRadius, float verticalRadius, float borderWidth);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetBorder(IntPtr annot, float* horizontalRadius, float* verticalRadius, float* borderWidth);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_HasKey(IntPtr annot, string key);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetStringValue(IntPtr annot, string key, [MarshalAs(UnmanagedType.LPWStr)] string value);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetStringValue(IntPtr annot, string key, ushort* buffer, uint buflen);

    [LibraryImport(DllName, StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetNumberValue(IntPtr annot, string key, float* value);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetAP(IntPtr annot, int appearanceMode, [MarshalAs(UnmanagedType.LPWStr)] string? value);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetFlags(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetFlags(IntPtr annot, int flags);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_SetFontColor(IntPtr handle, IntPtr annot, uint r, uint g, uint b);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetFontColor(IntPtr handle, IntPtr annot, uint* r, uint* g, uint* b);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetFontSize(IntPtr handle, IntPtr annot, float* value);

    // Annotation page objects & image stamp support
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_AppendObject(IntPtr annot, IntPtr pageObject);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetObjectCount(IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFAnnot_GetObject(IntPtr annot, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFPageObj_NewImageObj(IntPtr document);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFImageObj_SetBitmap(IntPtr* pages, int count, IntPtr imageObject, IntPtr bitmap);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFImageObj_SetMatrix(IntPtr imageObject, double a, double b, double c, double d, double e, double f);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFImageObj_GetBitmap(IntPtr imageObject);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFImageObj_GetRenderedBitmap(IntPtr document, IntPtr page, IntPtr imageObject);

    // Interactive Form Fields & Form Fill Environment
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDFDOC_InitFormFillEnvironment(IntPtr document, FPDF_FORMFILLINFO_V1* formInfo);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDFDOC_ExitFormFillEnvironment(IntPtr hHandle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FORM_OnAfterLoadPage(IntPtr page, IntPtr hHandle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FORM_OnBeforeClosePage(IntPtr page, IntPtr hHandle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FPDF_FFLDraw(IntPtr hHandle, IntPtr bitmap, IntPtr page, int startX, int startY, int sizeX, int sizeY, int rotate, int flags);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetFormFieldFlags(IntPtr handle, IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetFormFieldType(IntPtr hHandle, IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetFormFieldName(IntPtr hHandle, IntPtr annot, ushort* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetFormFieldAlternateName(IntPtr hHandle, IntPtr annot, ushort* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetFormFieldValue(IntPtr hHandle, IntPtr annot, ushort* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetFormFieldExportValue(IntPtr hHandle, IntPtr annot, ushort* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_IsChecked(IntPtr hHandle, IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_GetOptionCount(IntPtr hHandle, IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFAnnot_GetOptionLabel(IntPtr hHandle, IntPtr annot, int index, ushort* buffer, uint buflen);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDFAnnot_IsOptionSelected(IntPtr handle, IntPtr annot, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_SetFocusedAnnot(IntPtr handle, IntPtr annot);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_ForceToKillFocus(IntPtr hHandle);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_SelectAllText(IntPtr hHandle, IntPtr page);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial void FORM_ReplaceSelection(IntPtr hHandle, IntPtr page, [MarshalAs(UnmanagedType.LPWStr)] string wsText);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_SetIndexSelected(IntPtr hHandle, IntPtr page, int index, int selected);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_OnLButtonDown(IntPtr hHandle, IntPtr page, int modifier, double pageX, double pageY);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FORM_OnLButtonUp(IntPtr hHandle, IntPtr page, int modifier, double pageX, double pageY);

    // Signatures
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_GetSignatureCount(IntPtr document);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial IntPtr FPDF_GetSignatureObject(IntPtr document, int index);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetContents(IntPtr signature, void* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetByteRange(IntPtr signature, int* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetSubFilter(IntPtr signature, byte* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetReason(IntPtr signature, void* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetTime(IntPtr signature, byte* buffer, uint length);

    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial uint FPDFSignatureObj_GetDocMDPPermission(IntPtr signature);

    // Save
    [LibraryImport(DllName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    public static partial int FPDF_SaveAsCopy(IntPtr document, FPDF_FILEWRITE* fileWrite, uint flags);
}
