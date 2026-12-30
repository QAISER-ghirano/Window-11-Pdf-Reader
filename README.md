# Rust PDF Reader for Windows 11

A fast, lightweight, native **Windows 11 Fluent Design** PDF reader and annotator built in **Rust** with **Chromium PDFium**, **Windows 11 Neural OCR**, **XP-Pen / Windows Ink Stylus support**, **Touchscreen gestures**, and **live-file streaming** — packaged into a single ~8 MB installer with zero extra runtime dependencies.

---

## Screenshots

### Redesigned Aesthetic Home Library & Virtual Folders
*Organize your opened PDFs into color-coded Virtual Folders (drag-and-drop cards onto folders without moving your live files on disk), complete with reading progress bars and instant search.*

![Rust PDF Reader Home Library](docs/screenshots/home-library.png)

### Dark Mode, Enhanced OCR, Smooth Non-Overlapping Highlighter & Underline
*Silky rounded SDF highlights (zero overlap mud!), locked text-snap highlighting & underlining, floating `Copy | Highlight | Underline | Read` bar, reading progress bar, 4-tab sidebar (`Contents | Pages | Notes | Info`), and customizable `1`–`9` floating bar.*

![Rust PDF Reader Dark Mode OCR](docs/screenshots/dark-mode-reader.png)

### XP-Pen Stylus & Radial Quick-Wheel (`Q` or Barrel Button)
*1024-level Windows Ink pressure sensitivity, custom pressure curve & stabilizer sliders, hardware palm rejection, and a translucent Radial Quick-Wheel right at your pen tip.*

![Rust PDF Reader Radial Quick Wheel](docs/screenshots/xppen-radial-wheel.png)

### Native Windows 11 Resizable & Editable Context Menu
*Context-aware Copy / Highlight / Underline / Read / Recolor / Delete actions, custom quick-text stamps, keyboard shortcut badges, and live corner drag-to-resize.*

![Rust PDF Reader Context Menu](docs/screenshots/context-menu.png)

---

## Download & Install

To install on any **Windows 10 / Windows 11 (64-bit)** PC — **zero prerequisites or admin rights required**:

1. Download **`Rust PDF Reader Setup.exe`** from the [**GitHub Releases**](../../releases) page.
2. Run **`Rust PDF Reader Setup.exe`** and click **Install**.
   - Installs per-user into `%LOCALAPPDATA%\Programs\Rust PDF Reader`.
   - Creates **Desktop** and **Start Menu** shortcuts (pinnable to Start and Taskbar via `RustPdfReader.Windows11` AppUserModelID).
   - Registers **Rust PDF Reader** in Windows **Open with**, **Default apps** for `.pdf` files, and **Settings → Apps → Installed apps** with a clean 1-click uninstaller.

Silent install / uninstall commands:
```powershell
# Silent install
.\"Rust PDF Reader Setup.exe" --silent

# Silent uninstall
"$env:LOCALAPPDATA\Programs\Rust PDF Reader\Uninstall Rust PDF Reader.exe" --silent
```

---

## Key Features

### Reading, Navigation & Themes
- **Live-File Streaming & Hardware-Adaptive Pre-Rendering:** Opens 350 MB+ textbooks directly from disk with zero indexing bloat, monitors live changes (`F5` / auto-reload), and detects your laptop's RAM (`GlobalMemoryStatusEx`) to scale background page pre-rendering (`+1/-1` to `+6/-3` pages) and LRU texture caching automatically.
- **Two-Page Spread & Split-Screen Compare:** Toggle side-by-side book view or pin two open PDF tabs side-by-side inside one window.
- **Smart Margin Auto-Crop:** Visually trim excess white page borders while keeping all annotations, text selection, and links pixel-aligned.
- **Reading Themes:** **Auto (Windows 11 Sync)**, **Light**, **Warm Sepia (Eye-Care)** with warmth slider, and **Dark Mode** with hue-preserving page inversion.
- **Navigation History & Clickable Links:** Click internal TOC/footnote jumps and external URLs directly, then jump back/forward via toolbar buttons, `Alt+Left` / `Alt+Right`, or mouse side buttons.
- **Reading Progress Bar, Color Bookmarks & Study Timer:** Subtle top progress indicator, `Ctrl+D` color-tagged bookmarks, and an optional compact 25m/50m/15m Pomodoro timer.

### Annotations, OCR, Underlining & XP-Pen Stylus
- **Smooth SDF Highlighter (Zero Overlap Mud):** Single-pass anti-aliased rounded-pill & smooth-capsule blending with 10 colors (including **Red, Green & Black**) + custom RGB picker.
- **Text-Snap & Freehand Underline:** Hugs text baselines cleanly (locked to text so dragging selects text instead of moving annotations) or draws smooth freehand underlines (`Shift` for straight horizontal lines).
- **Enhanced Windows 11 Neural OCR:** Automatically recognizes text on scanned textbooks, dark-background lecture slides, rotated pages, and hybrid watermarked PDFs—powering Text Selection, `Ctrl+C` Copy, Text-Snap Highlight/Underline, and Windows SAPI 5 **Read Aloud**.
- **XP-Pen / Windows Ink Support:** Pressure-sensitive tapered ink, configurable pressure feel curve & stabilizer sliders, hardware palm rejection, tail/barrel eraser, hover nib ring, and **Radial Quick-Wheel** (`Q` or barrel button).
- **Rich Text, Rich Shapes & Clipboard Images (`Ctrl+V`):** Font family (**Segoe UI / Serif / Mono**), Bold, Italic, Note Card fill; Dashed borders, Soft Fill & Opacity for Rectangle/Circle/Arrow; paste screenshots/images directly with `Ctrl+V`.
- **Permanent Editable Saves:** Erase or recolor both new and previously saved PDF annotations and save atomically (`Ctrl+S` / `Ctrl+Shift+S`), backed by full Undo/Redo (`Ctrl+Z` / `Ctrl+Y`).

### Organization, Utilities & Multi-Window
- **Virtual Library Folders on Home:** Group books into color-coded folders via drag-and-drop without touching files on disk.
- **Notes Summary & Markdown Export:** Filter every highlight, underline, and note by type or color, click to jump, or export to `.md`.
- **Page Organizer:** Reorder, rotate, delete pages, insert **Blank / Lined / Grid** XP-Pen note pages, and merge PDFs directly in place.
- **Native Print (`Ctrl+P`), All-Tab Search (`Ctrl+F`), Session Restore, Crash-Safe Recovery, Tear-Off Multi-Window Tabs & Customizable `1`–`9` Shortcuts.**

---

## Building from Source

### Prerequisites
- Windows 10 (19041+) or Windows 11 (x64)
- [Rust stable toolchain](https://rustup.rs/) (MSVC target)
- `bin\pdfium.dll` (download from [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz))

### Run Tests & Build Installer
```powershell
# Run unit & integration tests
cargo test

# Build single-file distributable installer (release\Rust PDF Reader Setup.exe)
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Installer.ps1 -Version 2.0.0
```

---

## License

Licensed under the [MIT License](LICENSE).
