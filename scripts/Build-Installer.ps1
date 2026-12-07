param(
    [string]$Version = "1.0.0",
    [string]$OutputDir = (Join-Path $PSScriptRoot "..\release")
)

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$appProj = Join-Path $repoRoot "src\PdfReader.App\PdfReader.App.csproj"
$icoPath = Join-Path $repoRoot "src\PdfReader.App\Assets\AppIcon.ico"
$logoPngPath = Join-Path $repoRoot "src\PdfReader.App\Assets\Square150x150Logo.png"
$setupCs = Join-Path $repoRoot "installer\SetupProgram.cs"
$setupManifest = Join-Path $repoRoot "installer\setup.manifest"

$userDotnet = Join-Path $env:USERPROFILE ".dotnet"
if (Test-Path (Join-Path $userDotnet "sdk")) {
    $env:PATH = "$userDotnet;$env:PATH"
    $env:DOTNET_ROOT = $userDotnet
}

$cscPath = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $cscPath)) {
    throw "Windows .NET Framework C# compiler was not found at '$cscPath'."
}

$stagingRoot = Join-Path $repoRoot "obj\installer-staging"
$payloadDir = Join-Path $stagingRoot "payload"
$payloadZip = Join-Path $stagingRoot "payload.zip"

if (Test-Path $stagingRoot) {
    Remove-Item $stagingRoot -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $payloadDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

Write-Host "[1/4] Publishing 100% self-contained win-x64 PDF Reader (includes .NET 9 + Windows App SDK + PDFium)..."
& dotnet publish $appProj `
    -c Release `
    -p:Platform=x64 `
    -r win-x64 `
    --self-contained true `
    -p:WindowsPackageType=None `
    -p:WindowsAppSDKSelfContained=true `
    -p:DebugType=None `
    -p:DebugSymbols=false `
    -o $payloadDir

if ($LASTEXITCODE -ne 0) {
    throw "dotnet publish failed with exit code $LASTEXITCODE."
}

# Remove any stray .pdb files from native/SDK packages to keep installer compact
Get-ChildItem $payloadDir -Recurse -Filter "*.pdb" -File -ErrorAction SilentlyContinue | Remove-Item -Force

Write-Host "[2/4] Compiling standalone Uninstaller (Uninstall PDF Reader.exe)..."
$uninstallerOut = Join-Path $payloadDir "Uninstall PDF Reader.exe"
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
    throw "Failed to compile Uninstall PDF Reader.exe."
}

Write-Host "[3/4] Compressing application payload..."
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $payloadDir,
    $payloadZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false)

$zipMb = [math]::Round((Get-Item $payloadZip).Length / 1MB, 2)
Write-Host "      Compressed payload size: $zipMb MB"

Write-Host "[4/4] Compiling single-file graphical installer (PDF Reader Setup.exe)..."
$resolvedOutputDir = (Resolve-Path $OutputDir).Path
$setupExePath = Join-Path $resolvedOutputDir "PDF Reader Setup.exe"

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
    throw "Failed to compile PDF Reader Setup.exe."
}

$hash = (Get-FileHash -Path $setupExePath -Algorithm SHA256).Hash.ToLowerInvariant()
$shaFile = "$setupExePath.sha256"
Set-Content -Path $shaFile -Value "$hash  PDF Reader Setup.exe" -Encoding ASCII

# Clean temporary staging directory
Remove-Item $stagingRoot -Recurse -Force -ErrorAction SilentlyContinue

$finalSizeMb = [math]::Round((Get-Item $setupExePath).Length / 1MB, 2)
Write-Host ""
Write-Host "SUCCESS! Distributable installer created:"
Write-Host "  Installer : $setupExePath ($finalSizeMb MB)"
Write-Host "  SHA-256   : $hash"
