param(
    [string]$InstallDir = (Join-Path $PSScriptRoot "..\dist\PDF Reader")
)

$ErrorActionPreference = 'Stop'

$resolvedDir = (Resolve-Path $InstallDir).Path
$exePath = Join-Path $resolvedDir "PDF Reader.exe"
$icoPath = Join-Path $resolvedDir "Assets\AppIcon.ico"

if (-not (Test-Path $exePath)) {
    throw "PDF Reader.exe was not found at '$exePath'. Build the Release package first."
}
if (-not (Test-Path $icoPath)) {
    throw "AppIcon.ico was not found at '$icoPath'."
}

$progId = "PdfReader.Document.1"
$capRoot = "HKCU:\Software\PDF Reader\Capabilities"

# 1. Register application capabilities (Windows 11 Default Apps & Open With)
New-Item -Path $capRoot -Force | Out-Null
Set-ItemProperty -Path $capRoot -Name "ApplicationName" -Value "PDF Reader"
Set-ItemProperty -Path $capRoot -Name "ApplicationDescription" -Value "Native Windows 11 PDF Reader with annotations, interactive forms, digital signatures, and Read Aloud."
Set-ItemProperty -Path $capRoot -Name "ApplicationIcon" -Value "`"$icoPath`",0"

$fileAssocCap = Join-Path $capRoot "FileAssociations"
New-Item -Path $fileAssocCap -Force | Out-Null
Set-ItemProperty -Path $fileAssocCap -Name ".pdf" -Value $progId

$regApps = "HKCU:\Software\RegisteredApplications"
New-Item -Path $regApps -Force | Out-Null
Set-ItemProperty -Path $regApps -Name "PDF Reader" -Value "Software\PDF Reader\Capabilities"

# 2. Register ProgID for PDF Reader
$progIdRoot = "HKCU:\Software\Classes\$progId"
New-Item -Path $progIdRoot -Force | Out-Null
Set-ItemProperty -Path $progIdRoot -Name "(Default)" -Value "PDF Document"
Set-ItemProperty -Path $progIdRoot -Name "FriendlyTypeName" -Value "PDF Document"

$progIdIcon = Join-Path $progIdRoot "DefaultIcon"
New-Item -Path $progIdIcon -Force | Out-Null
Set-ItemProperty -Path $progIdIcon -Name "(Default)" -Value "`"$icoPath`",0"

$progIdOpen = Join-Path $progIdRoot "shell\open"
New-Item -Path $progIdOpen -Force | Out-Null
Set-ItemProperty -Path $progIdOpen -Name "FriendlyAppName" -Value "PDF Reader"
Set-ItemProperty -Path $progIdOpen -Name "Icon" -Value "`"$icoPath`",0"

$progIdCmd = Join-Path $progIdOpen "command"
New-Item -Path $progIdCmd -Force | Out-Null
Set-ItemProperty -Path $progIdCmd -Name "(Default)" -Value "`"$exePath`" `"%1`""

# 3. Add ProgID to .pdf OpenWithProgids so PDF Reader appears in Open With menu
$openWithProgids = "HKCU:\Software\Classes\.pdf\OpenWithProgids"
New-Item -Path $openWithProgids -Force | Out-Null
New-ItemProperty -Path $openWithProgids -Name $progId -PropertyType String -Value "" -Force | Out-Null

# 4. Register Applications\PDF Reader.exe & App Paths
$appKey = "HKCU:\Software\Classes\Applications\PDF Reader.exe"
New-Item -Path $appKey -Force | Out-Null
Set-ItemProperty -Path $appKey -Name "FriendlyAppName" -Value "PDF Reader"

$appIcon = Join-Path $appKey "DefaultIcon"
New-Item -Path $appIcon -Force | Out-Null
Set-ItemProperty -Path $appIcon -Name "(Default)" -Value "`"$icoPath`",0"

$appSupported = Join-Path $appKey "SupportedTypes"
New-Item -Path $appSupported -Force | Out-Null
New-ItemProperty -Path $appSupported -Name ".pdf" -PropertyType String -Value "" -Force | Out-Null

$appCmd = Join-Path $appKey "shell\open\command"
New-Item -Path $appCmd -Force | Out-Null
Set-ItemProperty -Path $appCmd -Name "(Default)" -Value "`"$exePath`" `"%1`""

$appPathsKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\PDF Reader.exe"
New-Item -Path $appPathsKey -Force | Out-Null
Set-ItemProperty -Path $appPathsKey -Name "(Default)" -Value $exePath
Set-ItemProperty -Path $appPathsKey -Name "Path" -Value $resolvedDir

# 5. Create Start Menu shortcut with custom Fluent icon
$startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$shortcutPath = Join-Path $startMenuDir "PDF Reader.lnk"
$wsh = New-Object -ComObject WScript.Shell
$shortcut = $wsh.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $exePath
$shortcut.WorkingDirectory = $resolvedDir
$shortcut.IconLocation = "$icoPath,0"
$shortcut.Description = "PDF Reader"
$shortcut.Save()

# 6. Notify Windows Shell to refresh Open With menu & icon cache immediately
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ShellNotify {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int wEventId, int uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@
[ShellNotify]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)

Write-Host "Registered PDF Reader in Open With, Default Apps, App Paths, and Start Menu:"
Write-Host "  Executable : $exePath"
Write-Host "  Icon       : $icoPath"
Write-Host "  Start Menu : $shortcutPath"
