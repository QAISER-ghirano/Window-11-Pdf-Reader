using Microsoft.UI.Dispatching;
using Microsoft.Windows.AppLifecycle;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.Activation;
using Windows.Storage;

namespace PdfReader.App;

public static class Program
{
    private const string SingleInstanceKey = "PdfReader.SingleInstance.Main";

    [STAThread]
    public static int Main(string[] args)
    {
        WinRT.ComWrappersSupport.InitializeComWrappers();

        try
        {
            AppActivationArguments activationArgs = AppInstance.GetCurrent().GetActivatedEventArgs();
            AppInstance mainInstance = AppInstance.FindOrRegisterForKey(SingleInstanceKey);

            if (!mainInstance.IsCurrent)
            {
                mainInstance.RedirectActivationToAsync(activationArgs).AsTask().GetAwaiter().GetResult();
                return 0;
            }

            mainInstance.Activated += OnRedirectedActivation;
        }
        catch (Exception ex)
        {
            App.WriteCrashLog("AppInstance init failed", ex);
        }

        Microsoft.UI.Xaml.Application.Start(p =>
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            var context = new DispatcherQueueSynchronizationContext(queue);
            SynchronizationContext.SetSynchronizationContext(context);
            _ = new App();
        });

        return 0;
    }

    private static void OnRedirectedActivation(object? sender, AppActivationArguments args)
    {
        if (Microsoft.UI.Xaml.Application.Current is App app)
        {
            app.DispatcherQueue.TryEnqueue(() => app.HandleActivation(args));
        }
    }

    public static IReadOnlyList<string> ExtractPdfPaths(AppActivationArguments? args, string[]? fallbackCommandLineArgs = null)
    {
        var paths = new List<string>();

        if (args is not null && args.Kind == ExtendedActivationKind.File && args.Data is IFileActivatedEventArgs fileArgs)
        {
            foreach (IStorageItem item in fileArgs.Files)
            {
                if (!string.IsNullOrWhiteSpace(item.Path) &&
                    string.Equals(Path.GetExtension(item.Path), ".pdf", StringComparison.OrdinalIgnoreCase))
                {
                    paths.Add(item.Path);
                }
            }
        }
        else if (args is not null && args.Kind == ExtendedActivationKind.Launch && args.Data is ILaunchActivatedEventArgs launchArgs)
        {
            ParseArgumentsIntoPaths(launchArgs.Arguments, paths);
        }

        if (paths.Count == 0 && fallbackCommandLineArgs is { Length: > 0 })
        {
            foreach (string arg in fallbackCommandLineArgs)
            {
                if (!string.IsNullOrWhiteSpace(arg) &&
                    !arg.StartsWith("-", StringComparison.Ordinal) &&
                    string.Equals(Path.GetExtension(arg), ".pdf", StringComparison.OrdinalIgnoreCase) &&
                    File.Exists(arg))
                {
                    paths.Add(Path.GetFullPath(arg));
                }
            }
        }

        return paths;
    }

    private static void ParseArgumentsIntoPaths(string? commandLine, List<string> paths)
    {
        if (string.IsNullOrWhiteSpace(commandLine))
        {
            return;
        }

        // Split respecting quoted file paths
        bool inQuotes = false;
        int tokenStart = -1;
        for (int i = 0; i <= commandLine.Length; i++)
        {
            char c = i < commandLine.Length ? commandLine[i] : ' ';
            if (c == '"')
            {
                if (inQuotes && tokenStart >= 0)
                {
                    string candidate = commandLine[tokenStart..i];
                    if (string.Equals(Path.GetExtension(candidate), ".pdf", StringComparison.OrdinalIgnoreCase) &&
                        File.Exists(candidate))
                    {
                        paths.Add(Path.GetFullPath(candidate));
                    }
                    tokenStart = -1;
                }
                else
                {
                    tokenStart = i + 1;
                }
                inQuotes = !inQuotes;
            }
            else if (!inQuotes && char.IsWhiteSpace(c))
            {
                if (tokenStart >= 0)
                {
                    string candidate = commandLine[tokenStart..i];
                    if (string.Equals(Path.GetExtension(candidate), ".pdf", StringComparison.OrdinalIgnoreCase) &&
                        File.Exists(candidate))
                    {
                        paths.Add(Path.GetFullPath(candidate));
                    }
                    tokenStart = -1;
                }
            }
            else if (tokenStart < 0)
            {
                tokenStart = i;
            }
        }
    }

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);
}
