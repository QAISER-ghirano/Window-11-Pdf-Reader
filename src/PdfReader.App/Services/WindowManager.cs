using Microsoft.UI.Xaml;
using PdfReader.App.ViewModels;
using PdfReader.App.Views;
using PdfReader.Core.Models;
using WinRT.Interop;

namespace PdfReader.App.Services;

public sealed class WindowManager
{
    private readonly List<MainWindow> _windows = new();
    private AppThemeMode _themeMode = AppThemeMode.System;

    public IReadOnlyList<MainWindow> Windows => _windows;

    public MainWindow? ActiveWindow => _windows.LastOrDefault();

    public AppThemeMode ThemeMode
    {
        get => _themeMode;
        set
        {
            _themeMode = value;
            ElementTheme elementTheme = value switch
            {
                AppThemeMode.Light => ElementTheme.Light,
                AppThemeMode.Dark => ElementTheme.Dark,
                _ => ElementTheme.Default
            };

            foreach (MainWindow window in _windows)
            {
                window.ApplyTheme(elementTheme, value);
            }
        }
    }

    public MainWindow CreateWindow(PdfTabViewModel? initialTab = null)
    {
        var window = new MainWindow(this, initialTab);
        _windows.Add(window);
        window.Closed += (_, _) => _windows.Remove(window);
        window.ApplyTheme(
            _themeMode switch
            {
                AppThemeMode.Light => ElementTheme.Light,
                AppThemeMode.Dark => ElementTheme.Dark,
                _ => ElementTheme.Default
            },
            _themeMode);
        window.Activate();
        return window;
    }

    public async Task OpenFilesAsync(IReadOnlyList<string> filePaths)
    {
        MainWindow target = ActiveWindow ?? CreateWindow();
        BringWindowToForeground(target);

        foreach (string path in filePaths)
        {
            await target.OpenFileInTabAsync(path);
        }
    }

    public void BringWindowToForeground(MainWindow window)
    {
        IntPtr hwnd = WindowNative.GetWindowHandle(window);
        if (hwnd != IntPtr.Zero)
        {
            Program.SetForegroundWindow(hwnd);
        }
        window.Activate();
    }
}
