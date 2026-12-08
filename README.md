# PDF Reader for Windows 11

A fast, native **Windows 11 Fluent Design** desktop PDF viewer and editor built with **C#**, **.NET 9**, **WinUI 3 (Windows App SDK)**, and **PDFium** — designed for Microsoft Edge PDF Reader parity in a lightweight, standalone desktop app.

---

## Screenshots

### Home UI Library & Automatic Book Indexing
*Recent & indexed PDF cards with cover previews, library search, pinning, and local cache management for instant reopening of large books.*

![PDF Reader Home Library](docs/screenshots/home-library.png)

### Reader with Floating Quick-Annotation Bar (`1`–`9`) & Zoom Controls
*Draggable Acrylic floating bar with Select (`1`), 2 Highlighters (`2`–`3`), 2 Pens (`4`–`5`), Eraser (`6`), Rectangle (`7`), Arrow (`8`), Write on PDF (`9`), live indexing status pill, and bottom-right floating zoom bar.*

![PDF Reader Floating Quick-Annotation Bar](docs/screenshots/reader-floating-bar.png)

### Resizable Contents / Bookmarks / Pages / Security Side Pane
*Drag the divider edge to resize the panel and add, edit, reorder, or remove Table of Contents entries directly.*

![PDF Reader Resizable Editable Contents Sidebar](docs/screenshots/contents-sidebar.png)

### Windows 11 Dark Mode & Dark Mode Page Inversion
*Native Fluent Dark Theme paired with hue-preserving page inversion for comfortable night reading.*

![PDF Reader Dark Mode Page Inversion](docs/screenshots/dark-mode-reader.png)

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

- **Windows 11 Fluent UI:** `MicaBackdrop` window chrome, multi-tab `TabView` (`Ctrl+T` / `Ctrl+W`, horizontal tab reordering, right-click move to new window), `DesktopAcrylicBackdrop` transient flyouts, **bottom-right floating zoom bar**, **draggable floating quick-annotation bar**, Light/Dark/System themes, and **Dark Mode Page Inversion**.
- **Fluid Document Viewing:** Asynchronous high-DPI PDFium rendering with LRU page caching, Single Page, Two-Page, and Two-Page with Separate Cover layouts, Fit to Width / Fit to Page / Custom Zoom (`Ctrl + Wheel` & pinch-to-zoom), 90° rotation (optional persistence on save), and distraction-free **Full Screen** (`Ctrl+F11` / `F11` / `Esc`).
- **Home UI Library & Instant Book Indexing:** New Windows 11 Fluent **Home** dashboard with recent/indexed PDF cards, rendered cover thumbnails, library search, pin/remove actions, and cache management. Opened PDFs are automatically indexed in the background (page layout, bookmarks, full-text search index, cover preview, and warm page cache) in RAM & compressed local cache so large PDF books reopen and `Ctrl+F` search almost instantaneously.
- **Navigation, Editable Contents & Search:** **Drag-to-resize Contents / Pages / Security side pane** (`220–560 px`, width remembered), **editable Table of Contents / Bookmarks** (add sections & sub-sections, edit titles & target pages, reorder, remove, persisted per PDF), lazy-loaded page thumbnails, direct page jump, floating `Ctrl+F` full-text search with indexed pre-filtering, and `F7` Caret Browsing.
- **Rich Annotations, Shapes & Images:**
  - **Floating Quick-Tool Bar (`1`–`9` Shortcuts):** Draggable bottom-center Acrylic pill with **Select (`1`)**, **2 Highlighters (`2`–`3`)**, **2 Pens (`4`–`5`)**, **Eraser (`6`)**, **Rectangle (`7`)**, **Arrow (`8`)**, and **Write on PDF (`9`)** — automatically disabled while typing in any text box or dialog so shortcuts never interfere with writing.
  - **Multiple Pen & Highlighter Presets:** 3 customizable pen presets, 3 highlighter presets (text-snap & freehand marker), and expanded 8–10 color palettes.
  - **Movable & Resizable Shapes:** Draw **Rectangles/Squares**, **Circles/Ovals**, and **Arrows** (hold `Shift` to constrain/snap 45°), then drag to move, resize, or adjust arrow endpoints — even after saving.
  - **Clipboard Image Copy & Paste:** Paste screenshots or images directly onto any page via **`Ctrl+V`**, toolbar button, or right-click menu; move, resize (aspect-ratio preserved), delete, and save cleanly into standard PDFs.
  - **Clean Write-on-PDF Tool:** Borderless typography with auto-growing text height and a sleek floating mini formatting pill (`A-` / `A+`, 4 quick colors, move grip, delete).
  - **Editable & Deletable Saved Annotations:** Erase or edit previously saved highlights, ink, shapes, text boxes, and images live and permanently save removals (`Ctrl+S` / `Ctrl+Shift+S`), with full **Undo / Redo** (`Ctrl+Z` / `Ctrl+Y`).
  - **Resizable & Editable Right-Click Context Menu:** Drag the bottom-right corner grip to resize live, or open **Edit, add or remove items...** to add/remove built-in actions, custom quick-text stamps, rename labels, reorder, and adjust text scale.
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
