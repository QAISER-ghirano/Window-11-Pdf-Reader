# PDF Reader for Windows 11

A fast, native **Windows 11 Fluent Design** desktop PDF viewer and editor built with **C#**, **.NET 9**, **WinUI 3 (Windows App SDK)**, and **PDFium** — designed for Microsoft Edge PDF Reader parity in a lightweight, standalone desktop app.

---

## Download & Install

To install on any **Windows 10 / Windows 11 (64-bit)** PC — **no .NET or Windows App Runtime prerequisites required**:

1. Download **`PDF Reader Setup.exe`** from the [**GitHub Releases**](../../releases) page (or build it locally with `.\scripts\Build-Installer.ps1`).
2. Run **`PDF Reader Setup.exe`**.
3. Choose your destination folder and shortcuts, then click **Install**.
   - Installs per-user (no administrator UAC prompt required).
   - Registers **PDF Reader** in Windows **Open with**, **Default apps** for `.pdf` files, **Start Menu**, **Desktop**, and **Settings → Apps → Installed apps** (with clean 1-click uninstallation).

Silent install / uninstall options:
```powershell
# Silent install
.\"PDF Reader Setup.exe" --silent

# Silent uninstall
"$env:LOCALAPPDATA\Programs\PDF Reader\Uninstall PDF Reader.exe" --silent
```

---

## Features

- **Windows 11 Fluent UI:** `MicaBackdrop` window chrome, multi-tab `TabView` (`Ctrl+T` / `Ctrl+W`, horizontal tab reordering, right-click move to new window), `DesktopAcrylicBackdrop` transient flyouts and floating fullscreen bar, Light/Dark/System themes, and **Dark Mode Page Inversion**.
- **Fluid Document Viewing:** Asynchronous high-DPI PDFium rendering with LRU page caching, Single Page, Two-Page, and Two-Page with Separate Cover layouts, Fit to Width / Fit to Page / Custom Zoom (`Ctrl + Wheel` & pinch-to-zoom), 90° rotation (optional persistence on save), and distraction-free **Full Screen** (`Ctrl+F11` / `F11` / `Esc`).
- **Navigation & Search:** Collapsible Table of Contents (bookmarks), lazy-loaded page thumbnails, direct page jump, floating `Ctrl+F` full-text search with match highlighting, and `F7` Caret Browsing.
- **Annotations & Editing:** Text & area **Highlight** (5-color palette + opacity slider), **Freehand Ink** (mouse, touch & Windows Ink stylus pressure/eraser tip), **Eraser**, movable/resizable **Add Text** boxes, **Sticky Note** comments, and full **Undo / Redo** (`Ctrl+Z` / `Ctrl+Y`) saved directly back to standard PDFs (`Ctrl+S` / `Ctrl+Shift+S`).
- **Forms, Security & Printing:** Interactive **AcroForm** filling (text boxes, password fields, checkboxes, radio buttons, dropdowns, list boxes), encrypted PDF password prompts & permission enforcement, cryptographic **CMS / PKCS#7 Digital Signature** verification, and native Windows 11 printing (`Ctrl+P`).
- **Read Aloud (TTS) & Accessibility:** Integrated `Windows.Media.SpeechSynthesis` playback bar with natural/system voices, `0.5x–2.5x` speed control, synchronized word & sentence highlighting, and UI Automation screen-reader support.

---

## Building from Source

### Prerequisites
- Windows 10 (19041+) or Windows 11 (x64)
- [.NET 9 SDK](https://dotnet.microsoft.com/download/dotnet/9.0) (`9.0.100` or newer)

### Run Tests
```powershell
dotnet test .\tests\PdfReader.Core.Tests\PdfReader.Core.Tests.csproj -p:Platform=x64
```

### Build Single-File Distributable Installer (`PDF Reader Setup.exe`)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Installer.ps1
```
This produces the standalone, zero-dependency graphical installer at:
```text
release\PDF Reader Setup.exe
release\PDF Reader Setup.exe.sha256
```

---

## Publishing to GitHub

1. Create a new repository on GitHub (for example, `pdf-reader-win11`).
2. Push this project:
   ```powershell
   git init
   git add .
   git commit -m "Initial release of PDF Reader v1.0.0"
   git branch -M main
   git remote add origin https://github.com/QAISER-ghirano/Window-11-Pdf-Reader.git
   git push -u origin main
   ```
3. To publish a release for friends & users:
   - Either upload `release\PDF Reader Setup.exe` directly on GitHub under **Releases → Draft a new release**, **or**
   - Push a version tag (`git tag v1.0.0; git push origin v1.0.0`) to trigger the included GitHub Actions workflow (`.github/workflows/release.yml`) which automatically builds, tests, packages, and publishes `PDF Reader Setup.exe` to GitHub Releases.

---

## License

Licensed under the [MIT License](LICENSE).
