using System.Reflection;
using System.Runtime.InteropServices;

namespace PdfReader.Core.Pdfium;

/// <summary>
/// Manages one-time native PDFium library resolution and initialization across packaged MSIX,
/// unpackaged desktop, and test runner environments.
/// </summary>
public static class PdfiumLibrary
{
    private static readonly object SyncRoot = new();
    private static bool _resolverRegistered;
    private static bool _initialized;

    public static void EnsureInitialized()
    {
        lock (SyncRoot)
        {
            if (!_resolverRegistered)
            {
                NativeLibrary.SetDllImportResolver(typeof(PdfiumNative).Assembly, ResolvePdfiumLibrary);
                _resolverRegistered = true;
            }

            if (!_initialized)
            {
                PdfiumNative.FPDF_InitLibrary();
                _initialized = true;
            }
        }
    }

    public static void Shutdown()
    {
        lock (SyncRoot)
        {
            if (_initialized)
            {
                PdfiumNative.FPDF_DestroyLibrary();
                _initialized = false;
            }
        }
    }

    private static IntPtr ResolvePdfiumLibrary(string libraryName, Assembly assembly, DllImportSearchPath? searchPath)
    {
        if (!string.Equals(libraryName, "pdfium", StringComparison.OrdinalIgnoreCase) &&
            !string.Equals(libraryName, "pdfium.dll", StringComparison.OrdinalIgnoreCase))
        {
            return IntPtr.Zero;
        }

        string rid = RuntimeInformation.ProcessArchitecture switch
        {
            Architecture.Arm64 => "win-arm64",
            Architecture.X86 => "win-x86",
            _ => "win-x64"
        };

        string archFolder = RuntimeInformation.ProcessArchitecture switch
        {
            Architecture.Arm64 => "arm64",
            Architecture.X86 => "x86",
            _ => "x64"
        };

        string baseDir = AppContext.BaseDirectory;
        string[] candidatePaths =
        {
            Path.Combine(baseDir, "pdfium.dll"),
            Path.Combine(baseDir, "runtimes", rid, "native", "pdfium.dll"),
            Path.Combine(baseDir, archFolder, "pdfium.dll"),
            Path.Combine(Path.GetDirectoryName(assembly.Location) ?? baseDir, "pdfium.dll"),
            Path.Combine(Path.GetDirectoryName(assembly.Location) ?? baseDir, "runtimes", rid, "native", "pdfium.dll")
        };

        foreach (string candidate in candidatePaths)
        {
            if (File.Exists(candidate) && NativeLibrary.TryLoad(candidate, out IntPtr handle))
            {
                return handle;
            }
        }

        return NativeLibrary.TryLoad("pdfium.dll", assembly, searchPath, out IntPtr defaultHandle)
            ? defaultHandle
            : IntPtr.Zero;
    }
}
