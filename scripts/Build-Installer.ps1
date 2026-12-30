param(
    [string]$Version = "2.0.0",
    [string]$OutputDir = (Join-Path $PSScriptRoot "..\release")
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$icoPath = Join-Path $repoRoot "assets\AppIcon.ico"
$logoPngPath = Join-Path $repoRoot "assets\Square150x150Logo.png"
$pdfiumDll = Join-Path $repoRoot "bin\pdfium.dll"
$setupCs = Join-Path $repoRoot "installer\SetupProgram.cs"
$setupManifest = Join-Path $repoRoot "installer\setup.manifest"

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

$cscPath = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $cscPath)) {
    throw "Windows .NET Framework C# compiler was not found at '$cscPath'."
}

$stagingRoot = Join-Path $repoRoot "target\installer-staging"
$payloadDir = Join-Path $stagingRoot "payload"
$payloadZip = Join-Path $stagingRoot "payload.zip"

if (Test-Path $stagingRoot) {
    Remove-Item $stagingRoot -Recurse -Force
}
New-Item -ItemType Directory -Force -Path (Join-Path $payloadDir "Assets") | Out-Null
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

Write-Host "[1/4] Building optimized Rust PDF Reader (x64)..."
Push-Location $repoRoot
try {
    & cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}

$builtExe = Join-Path $repoRoot "target\release\PdfReader.exe"
if (-not (Test-Path $builtExe)) {
    throw "Built executable not found at '$builtExe'."
}
if (-not (Test-Path $pdfiumDll)) {
    throw "pdfium.dll not found at '$pdfiumDll'."
}

# Stage clean self-contained Rust payload
Copy-Item -Force $builtExe (Join-Path $payloadDir "Rust PDF Reader.exe")
Copy-Item -Force $pdfiumDll (Join-Path $payloadDir "pdfium.dll")
Copy-Item -Force $icoPath (Join-Path $payloadDir "Assets\AppIcon.ico")

# Also keep dist\ in sync
$distDir = Join-Path $repoRoot "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null
Copy-Item -Force $builtExe (Join-Path $distDir "Rust PDF Reader.exe")
Copy-Item -Force $pdfiumDll (Join-Path $distDir "pdfium.dll")

Write-Host "[2/4] Compiling standalone Uninstaller (Uninstall Rust PDF Reader.exe)..."
$uninstallerOut = Join-Path $payloadDir "Uninstall Rust PDF Reader.exe"
& $cscPath `
    /nologo `
    /optimize+ `
    /target:winexe `
    /platform:x64 `
    /d:UNINSTALLER_ONLY `
    "/out:$uninstallerOut" `
    "/win32icon:$icoPath" `
    "/win32manifest:$setupManifest" `
    /r:System.dll `
    /r:System.Core.dll `
    /r:System.Drawing.dll `
    /r:System.Windows.Forms.dll `
    /r:System.IO.Compression.dll `
    /r:System.IO.Compression.FileSystem.dll `
    $setupCs

if ($LASTEXITCODE -ne 0) {
    throw "Failed to compile Uninstall Rust PDF Reader.exe."
}

Write-Host "[3/4] Compressing Rust PDF Reader payload..."
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $payloadDir,
    $payloadZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false)

$zipMb = [math]::Round((Get-Item $payloadZip).Length / 1MB, 2)
Write-Host "      Compressed payload size: $zipMb MB"

Write-Host "[4/4] Compiling single-file graphical installer (Rust PDF Reader Setup.exe)..."
$resolvedOutputDir = (Resolve-Path $OutputDir).Path
$setupExePath = Join-Path $resolvedOutputDir "Rust PDF Reader Setup.exe"

& $cscPath `
    /nologo `
    /optimize+ `
    /target:winexe `
    /platform:x64 `
    "/out:$setupExePath" `
    "/win32icon:$icoPath" `
    "/win32manifest:$setupManifest" `
    "/resource:$payloadZip,PdfReader.Payload.zip" `
    "/resource:$logoPngPath,PdfReader.Logo.png" `
    /r:System.dll `
    /r:System.Core.dll `
    /r:System.Drawing.dll `
    /r:System.Windows.Forms.dll `
    /r:System.IO.Compression.dll `
    /r:System.IO.Compression.FileSystem.dll `
    $setupCs

if ($LASTEXITCODE -ne 0) {
    throw "Failed to compile Rust PDF Reader Setup.exe."
}

$hash = (Get-FileHash -Path $setupExePath -Algorithm SHA256).Hash.ToLowerInvariant()
$shaFile = "$setupExePath.sha256"
Set-Content -Path $shaFile -Value "$hash  Rust PDF Reader Setup.exe" -Encoding ASCII

Remove-Item $stagingRoot -Recurse -Force -ErrorAction SilentlyContinue

$finalSizeMb = [math]::Round((Get-Item $setupExePath).Length / 1MB, 2)
Write-Host ""
Write-Host "SUCCESS! Distributable Windows 11 installer created:"
Write-Host "  Installer : $setupExePath ($finalSizeMb MB)"
Write-Host "  SHA-256   : $hash"
