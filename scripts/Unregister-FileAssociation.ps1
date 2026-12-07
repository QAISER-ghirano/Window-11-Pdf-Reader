$ErrorActionPreference = 'Continue'

$progId = "PdfReader.Document.1"
$regApps = "HKCU:\Software\RegisteredApplications"
if (Test-Path $regApps) {
    Remove-ItemProperty -Path $regApps -Name "PDF Reader" -ErrorAction SilentlyContinue
}

$openWithProgids = "HKCU:\Software\Classes\.pdf\OpenWithProgids"
if (Test-Path $openWithProgids) {
    Remove-ItemProperty -Path $openWithProgids -Name $progId -ErrorAction SilentlyContinue
}

foreach ($key in @(
    "HKCU:\Software\PDF Reader",
    "HKCU:\Software\Classes\$progId",
    "HKCU:\Software\Classes\Applications\PDF Reader.exe",
    "HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\PDF Reader.exe"
)) {
    if (Test-Path $key) {
        Remove-Item -Path $key -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$shortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\PDF Reader.lnk"
if (Test-Path $shortcutPath) {
    Remove-Item $shortcutPath -Force -ErrorAction SilentlyContinue
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellNotifyCleanup {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, int uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
[ShellNotifyCleanup]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
Write-Host "Unregistered PDF Reader file associations and Start Menu shortcut."
