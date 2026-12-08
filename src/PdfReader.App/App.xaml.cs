using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using PdfReader.App.Services;
using PdfReader.Core.Pdfium;

namespace PdfReader.App;

public partial class App : Application
{
    public DispatcherQueue DispatcherQueue { get; }
    public WindowManager WindowManager { get; }

    public App()
    {
        InitializeComponent();
        DispatcherQueue = DispatcherQueue.GetForCurrentThread();
        WindowManager = new WindowManager();
        UnhandledException += OnUnhandledException;
    }

    protected override async void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            PdfiumLibrary.EnsureInitialized();

            AppActivationArguments? activationArgs = null;
            try
            {
                activationArgs = AppInstance.GetCurrent().GetActivatedEventArgs();
            }
            catch (Exception ex)
            {
                WriteCrashLog("GetActivatedEventArgs failed", ex);
            }

            string[] rawArgs = Environment.GetCommandLineArgs().Skip(1).ToArray();
            IReadOnlyList<string> filePaths = Program.ExtractPdfPaths(activationArgs, rawArgs);

            var mainWindow = WindowManager.CreateWindow();
            int capIdx = Array.IndexOf(rawArgs, "--capture-screenshots");
            if (capIdx >= 0 && capIdx + 1 < rawArgs.Length)
            {
                await mainWindow.RunScreenshotCaptureAsync(rawArgs[capIdx + 1], filePaths);
                Exit();
                return;
            }

            if (filePaths.Count > 0)
            {
                foreach (string path in filePaths)
                {
                    await mainWindow.OpenFileInTabAsync(path);
                }
            }
        }
        catch (Exception ex)
        {
            WriteCrashLog("OnLaunched failed", ex);
        }
    }

    public async void HandleActivation(AppActivationArguments activationArgs)
    {
        IReadOnlyList<string> paths = Program.ExtractPdfPaths(activationArgs);
        if (paths.Count > 0)
        {
            await WindowManager.OpenFilesAsync(paths);
        }
        else if (WindowManager.ActiveWindow is { } active)
        {
            WindowManager.BringWindowToForeground(active);
        }
    }

    private void OnUnhandledException(object sender, Microsoft.UI.Xaml.UnhandledExceptionEventArgs e)
    {
        WriteCrashLog("Unhandled UI exception", e.Exception);
    }

    public static void WriteCrashLog(string context, Exception ex)
    {
        try
        {
            string dir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "PdfReader");
            Directory.CreateDirectory(dir);
            File.AppendAllText(
                Path.Combine(dir, "crash.log"),
                $"[{DateTimeOffset.Now:O}] {context}: {ex}\n\n");
        }
        catch
        {
            // Ignore logging errors
        }
    }
}
