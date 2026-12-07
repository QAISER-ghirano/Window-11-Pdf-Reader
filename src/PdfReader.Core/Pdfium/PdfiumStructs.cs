using System.Runtime.InteropServices;

namespace PdfReader.Core.Pdfium;

[StructLayout(LayoutKind.Sequential)]
public struct FS_RECTF
{
    public float Left;
    public float Top;
    public float Right;
    public float Bottom;
}

[StructLayout(LayoutKind.Sequential)]
public struct FS_POINTF
{
    public float X;
    public float Y;
}

[StructLayout(LayoutKind.Sequential)]
public struct FS_QUADPOINTSF
{
    public float X1;
    public float Y1;
    public float X2;
    public float Y2;
    public float X3;
    public float Y3;
    public float X4;
    public float Y4;
}

[StructLayout(LayoutKind.Sequential)]
public struct FS_MATRIX
{
    public float A;
    public float B;
    public float C;
    public float D;
    public float E;
    public float F;
}

[StructLayout(LayoutKind.Sequential)]
public struct FPDF_SYSTEMTIME
{
    public ushort wYear;
    public ushort wMonth;
    public ushort wDayOfWeek;
    public ushort wDay;
    public ushort wHour;
    public ushort wMinute;
    public ushort wSecond;
    public ushort wMilliseconds;
}

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int FpdfWriteBlockDelegate(IntPtr pThis, IntPtr pData, uint size);

[StructLayout(LayoutKind.Sequential)]
public struct FPDF_FILEWRITE
{
    public int Version;
    public IntPtr WriteBlock;
}

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_ReleaseDelegate(IntPtr pThis);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_InvalidateDelegate(IntPtr pThis, IntPtr page, double left, double top, double right, double bottom);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_OutputSelectedRectDelegate(IntPtr pThis, IntPtr page, double left, double top, double right, double bottom);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_SetCursorDelegate(IntPtr pThis, int nCursorType);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int FFI_SetTimerDelegate(IntPtr pThis, int uElapse, IntPtr lpTimerFunc);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_KillTimerDelegate(IntPtr pThis, int nTimerID);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate FPDF_SYSTEMTIME FFI_GetLocalTimeDelegate(IntPtr pThis);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_OnChangeDelegate(IntPtr pThis);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate IntPtr FFI_GetPageDelegate(IntPtr pThis, IntPtr document, int nPageIndex);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate IntPtr FFI_GetCurrentPageDelegate(IntPtr pThis, IntPtr document);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate int FFI_GetRotationDelegate(IntPtr pThis, IntPtr page);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_ExecuteNamedActionDelegate(IntPtr pThis, IntPtr namedAction);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_SetTextFieldFocusDelegate(IntPtr pThis, IntPtr value, uint valueLen, int isFocus);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_DoURIActionDelegate(IntPtr pThis, IntPtr bsURI);

[UnmanagedFunctionPointer(CallingConvention.Cdecl)]
public delegate void FFI_DoGoToActionDelegate(IntPtr pThis, int nPageIndex, int zoomMode, IntPtr fPosArray, int sizeofArray);

/// <summary>
/// Exact ABI-matched layout of _FPDF_FORMFILLINFO (version 1) from fpdf_formfill.h.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public struct FPDF_FORMFILLINFO_V1
{
    public int Version;
    public IntPtr Release;
    public IntPtr FFI_Invalidate;
    public IntPtr FFI_OutputSelectedRect;
    public IntPtr FFI_SetCursor;
    public IntPtr FFI_SetTimer;
    public IntPtr FFI_KillTimer;
    public IntPtr FFI_GetLocalTime;
    public IntPtr FFI_OnChange;
    public IntPtr FFI_GetPage;
    public IntPtr FFI_GetCurrentPage;
    public IntPtr FFI_GetRotation;
    public IntPtr FFI_ExecuteNamedAction;
    public IntPtr FFI_SetTextFieldFocus;
    public IntPtr FFI_DoURIAction;
    public IntPtr FFI_DoGoToAction;
    public IntPtr m_pJsPlatform;
}
