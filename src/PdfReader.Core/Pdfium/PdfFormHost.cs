using System.Runtime.InteropServices;

namespace PdfReader.Core.Pdfium;

/// <summary>
/// Pins the PDFium FPDF_FORMFILLINFO V1 callback table and manages an FPDF_FORMHANDLE
/// for AcroForm evaluation, appearance stream regeneration, and interaction.
/// </summary>
public sealed unsafe class PdfFormHost : IDisposable
{
    private readonly IntPtr _document;
    private readonly Func<int, IntPtr> _resolveLoadedPage;
    private readonly Func<int, int> _resolvePageRotation;

    private readonly FFI_InvalidateDelegate _invalidateDelegate;
    private readonly FFI_SetCursorDelegate _setCursorDelegate;
    private readonly FFI_SetTimerDelegate _setTimerDelegate;
    private readonly FFI_KillTimerDelegate _killTimerDelegate;
    private readonly FFI_OnChangeDelegate _onChangeDelegate;
    private readonly FFI_GetPageDelegate _getPageDelegate;
    private readonly FFI_GetCurrentPageDelegate _getCurrentPageDelegate;
    private readonly FFI_GetRotationDelegate _getRotationDelegate;
    private readonly FFI_ExecuteNamedActionDelegate _executeNamedActionDelegate;
    private readonly FFI_DoURIActionDelegate _doUriActionDelegate;
    private readonly FFI_DoGoToActionDelegate _doGoToActionDelegate;

    private FPDF_FORMFILLINFO_V1* _formInfoPtr;
    private IntPtr _formHandle;
    private int _nextTimerId = 1;
    private bool _disposed;

    public IntPtr FormHandle => _formHandle;

    public PdfFormHost(
        IntPtr document,
        Func<int, IntPtr> resolveLoadedPage,
        Func<int, int> resolvePageRotation)
    {
        _document = document;
        _resolveLoadedPage = resolveLoadedPage;
        _resolvePageRotation = resolvePageRotation;

        _invalidateDelegate = (_, _, _, _, _, _) => { };
        _setCursorDelegate = (_, _) => { };
        _setTimerDelegate = (_, _, _) => Interlocked.Increment(ref _nextTimerId);
        _killTimerDelegate = (_, _) => { };
        _onChangeDelegate = _ => { };
        _getPageDelegate = (_, doc, pageIndex) => doc == _document ? _resolveLoadedPage(pageIndex) : IntPtr.Zero;
        _getCurrentPageDelegate = (_, doc) => doc == _document ? _resolveLoadedPage(0) : IntPtr.Zero;
        _getRotationDelegate = (_, page) => _resolvePageRotation(0);
        _executeNamedActionDelegate = (_, _) => { };
        _doUriActionDelegate = (_, _) => { };
        _doGoToActionDelegate = (_, _, _, _, _) => { };

        _formInfoPtr = (FPDF_FORMFILLINFO_V1*)NativeMemory.AllocZeroed((nuint)sizeof(FPDF_FORMFILLINFO_V1));
        _formInfoPtr->Version = 1;
        _formInfoPtr->FFI_Invalidate = Marshal.GetFunctionPointerForDelegate(_invalidateDelegate);
        _formInfoPtr->FFI_SetCursor = Marshal.GetFunctionPointerForDelegate(_setCursorDelegate);
        _formInfoPtr->FFI_SetTimer = Marshal.GetFunctionPointerForDelegate(_setTimerDelegate);
        _formInfoPtr->FFI_KillTimer = Marshal.GetFunctionPointerForDelegate(_killTimerDelegate);
        _formInfoPtr->FFI_OnChange = Marshal.GetFunctionPointerForDelegate(_onChangeDelegate);
        _formInfoPtr->FFI_GetPage = Marshal.GetFunctionPointerForDelegate(_getPageDelegate);
        _formInfoPtr->FFI_GetCurrentPage = Marshal.GetFunctionPointerForDelegate(_getCurrentPageDelegate);
        _formInfoPtr->FFI_GetRotation = Marshal.GetFunctionPointerForDelegate(_getRotationDelegate);
        _formInfoPtr->FFI_ExecuteNamedAction = Marshal.GetFunctionPointerForDelegate(_executeNamedActionDelegate);
        _formInfoPtr->FFI_DoURIAction = Marshal.GetFunctionPointerForDelegate(_doUriActionDelegate);
        _formInfoPtr->FFI_DoGoToAction = Marshal.GetFunctionPointerForDelegate(_doGoToActionDelegate);

        _formHandle = PdfiumNative.FPDFDOC_InitFormFillEnvironment(document, _formInfoPtr);
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        if (_formHandle != IntPtr.Zero)
        {
            PdfiumNative.FPDFDOC_ExitFormFillEnvironment(_formHandle);
            _formHandle = IntPtr.Zero;
        }

        if (_formInfoPtr is not null)
        {
            NativeMemory.Free(_formInfoPtr);
            _formInfoPtr = null;
        }
    }
}
