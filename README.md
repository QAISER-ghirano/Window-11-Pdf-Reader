<div align="center">

<img src="assets/AppIcon.png" alt="Rust PDF Reader Icon" width="96" height="96" />

# Rust PDF Reader `v2.0.0`

**A fast, ultra-lightweight, native Windows 11 Fluent Design PDF reader & annotator rewritten from scratch in Rust + Chromium PDFium.**

[![Release](https://img.shields.io/badge/Release-v2.0.0-006B76?style=for-the-badge)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v2.0.0)
[![Language](https://img.shields.io/badge/Built%20with-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-0078D4?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/latest)
[![Installer](https://img.shields.io/badge/Installer-8.03%20MB-15803D?style=for-the-badge)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v2.0.0/Rust.PDF.Reader.Setup.exe)
[![License: MIT](https://img.shields.io/badge/License-MIT-64748B?style=for-the-badge)](LICENSE)

[**Download Rust PDF Reader Setup.exe (v2.0.0 — 8.03 MB)**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v2.0.0/Rust.PDF.Reader.Setup.exe) · [**Release Notes**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v2.0.0) · [**Report an Issue**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/issues)

</div>

---

## v2.0.0 (Rust) vs v1.x (C# / WinUI 3) — Why Rebuilding in Rust Is Better

Version **2.0.0** is a complete ground-up rewrite from C#/.NET 9/WinUI 3 to **native Rust**, delivering dramatic wins in size, speed, memory efficiency, annotation aesthetics, OCR reliability, and study workflows:

| Category | Old `v1.2.0` (C# / .NET 9 / WinUI 3) | New `v2.0.0` (**Rust** + PDFium) | Key Advantage in v2.0.0 |
| :--- | :--- | :--- | :--- |
| **Installer Size** | `71.41 MB` | **`8.03 MB`** | **~9× smaller** download — zero .NET or Windows App Runtime bloat |
| **Installed Footprint** | `~180 MB` | **`16.1 MB`** | **~11× lighter** on disk, instant launch |
| **Opening Large Books (350+ MB)** | Background full-book indexing created large cache files on disk | **Direct live-file streaming** from disk + hardware-adaptive RAM prefetch | **Zero indexing lag**, zero duplicate cache bloat, instant `F5` / auto-reload |
| **RAM & Page Pre-Rendering** | Static cache size | **Hardware-adaptive** (`GlobalMemoryStatusEx`: `+1/-1` to `+6/-3` pages & 16–96 page LRU) | Automatically scales speed with your laptop's RAM |
| **Highlighter Quality** | Sharp 90° rectangles; overlapping passes turned muddy/dark | **Single-pass SDF anti-aliased rounded-pill & capsule compositor** + 10 colors (incl. **Red, Green & Black**) + custom RGB | Silky rounded edges, **zero overlap double-darkening** in Light, Sepia & Dark modes |
| **Text-Snap Behavior** | Highlight boxes could accidentally be dragged off text | **Locked Text-Snap** for Highlights & Underlines | Sticks permanently to text; dragging over highlights cleanly selects text |
| **Underlining** | Not available | **Full Text-Snap + Freehand Underline** (in toolbar, floating bar, Radial Wheel & selection pill) | Seamless underlining with `Shift` straight-line snap & permanent PDF save |
| **Scanned PDF / Slide OCR** | Basic / missed dark slides, rotated & hybrid PDFs | **Enhanced Windows 11 Neural OCR** (auto dark-slide inversion, contrast stretch, 1600–2000 px, hybrid & rotated pages) | Select, `Ctrl+C`, Highlight, Underline & Read Aloud work reliably on scanned books |
| **XP-Pen / Stylus Ink** | Basic mouse/pen input | **Native Windows Ink (`WM_POINTER`)**: 1024-level pressure curve, stabilizer slider, palm rejection, tail/barrel eraser & **Radial Quick-Wheel (`Q`)** | True tablet-class handwriting feel without leaving the canvas |
| **Home Library Organization** | Flat recent list with shortcut clutter | **Decluttered two-pane gallery + Virtual Library Folders** (drag-and-drop cards onto color folders) | Organize books into folders cleanly without moving live PDF files on disk |
| **Reading Layouts & Themes** | Light / Dark only | **Auto (Windows 11 Sync), Light, Warm Sepia (Eye-Care), Dark**, **Two-Page Spread**, **Split-Screen Compare** & **Smart Margin Auto-Crop** | Compare two textbooks side-by-side & trim blank margins automatically |
| **Study & Document Power Tools** | Basic TOC editor | **Notes Summary Panel + Markdown Export**, **Page Organizer** (reorder, delete, rotate, insert Blank/Lined/Grid pages, merge PDFs), **Clickable Links + `Alt+Left/Right` History**, **Study Timer**, **Session Restore**, **Crash Recovery** & **Tear-Off Windows** | Complete study & annotation suite in 16 MB |

---

## Screenshots

### Redesigned Aesthetic Home Library & Virtual Folders
*Organize your opened PDFs into color-coded Virtual Folders (drag any card onto a folder without moving your live files on disk), with reading progress bars and instant library search.*

![Rust PDF Reader Home Library](docs/screenshots/home-library.png)

### Dark Mode, Enhanced OCR, Smooth Non-Overlapping Highlighter & Underline
*Silky rounded SDF highlights (zero overlap mud!), locked text-snap highlighting & underlining, floating `Copy | Highlight | Underline | Read` bar, reading progress line, 4-tab sidebar (`Contents | Pages | Notes | Info`), and customizable `1`–`9` floating bar.*

![Rust PDF Reader Dark Mode OCR](docs/screenshots/dark-mode-reader.png)

### XP-Pen Stylus & Radial Quick-Wheel (`Q` or Stylus Barrel Button)
*1024-level Windows Ink pressure sensitivity, custom pressure curve & stabilizer sliders, hardware palm rejection, and a translucent Radial Quick-Wheel right at your pen tip.*

![Rust PDF Reader Radial Quick Wheel](docs/screenshots/xppen-radial-wheel.png)

### Native Windows 11 Resizable & Customizable Context Menu
*Context-aware Copy / Highlight / Underline / Read / Recolor / Delete actions, custom quick-text stamps, keyboard shortcut badges, and live corner drag-to-resize.*

![Rust PDF Reader Context Menu](docs/screenshots/context-menu.png)

---

## Technology Stack & Languages Used

- **Core Application — Rust (`edition 2021`, 93.6% of codebase):** Memory-safe, zero-GC native x64 binary built with [`eframe` / `egui`](https://github.com/emilk/egui), LTO-optimized (`opt-level = 3`, `strip = true`), and custom Windows 11 DWM Mica/Acrylic chrome (`Segoe UI` + `Segoe Fluent Icons`).
- **PDF Rendering & Editing Engine — Chromium PDFium (`pdfium-render`):** High-DPI async rendering, vector text extraction, clickable internal/external links, atomic annotation persistence, and live PDF page organization (reorder, rotate, delete, insert vector note pages, merge).
- **Native Windows 11 OS Integrations (`windows` & `windows-sys`):**
  - `WM_POINTER` / Windows Ink API for **XP-Pen** pressure, tilt, barrel button, tail eraser, and palm rejection.
  - `Windows.Media.Ocr.OcrEngine` for on-device **Neural OCR** with custom dark-slide auto-inversion & contrast enhancement.
  - Windows SAPI 5 (`ISpVoice`) for zero-subprocess **Read Aloud**.
  - Win32 `GlobalMemoryStatusEx` (RAM-adaptive pre-rendering), `PrintDlgW` + GDI 300-DPI printing, `AppsUseLightTheme` Auto theme sync, and native multi-format clipboard (`CF_DIBV5` / `PNG` / `CF_HDROP`).
- **Self-Contained Graphical Installer — Lightweight C# / WinForms wrapper (`installer/SetupProgram.cs`):** Compiles directly via Windows' built-in `.NET Framework` compiler into a single 8.03 MB zero-prerequisite `Rust PDF Reader Setup.exe` with Desktop & pinnable Start Menu shortcuts.

---

## Download & Install

To install on any **Windows 10 / Windows 11 (64-bit)** PC — **no runtimes or administrator privileges required**:

1. Download [**`Rust PDF Reader Setup.exe`**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v2.0.0/Rust.PDF.Reader.Setup.exe) from the [**v2.0.0 Release**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v2.0.0).
2. Run **`Rust PDF Reader Setup.exe`** and click **Install**.
   - Installs per-user into `%LOCALAPPDATA%\Programs\Rust PDF Reader`.
   - Creates **Desktop** and **Start Menu** shortcuts (pinnable to Start and Taskbar via `RustPdfReader.Windows11`).
   - Registers **Rust PDF Reader** in Windows **Open with**, **Default apps** for `.pdf`, and **Settings → Apps → Installed apps** with a clean 1-click uninstaller.

Silent install / uninstall:
```powershell
# Silent install
.\"Rust PDF Reader Setup.exe" --silent

# Silent uninstall
"$env:LOCALAPPDATA\Programs\Rust PDF Reader\Uninstall Rust PDF Reader.exe" --silent
```

---

## Complete Feature Overview

### Reading, Layouts & Comfort
- **Live-File Streaming & Hardware-Adaptive Pre-Rendering:** Opens 350 MB+ PDFs instantly from disk, watches for external disk changes (`F5` / auto-reload), and automatically adapts idle pre-rendering (`+1/-1` to `+6/-3` pages) & LRU cache size to your laptop's RAM.
- **Two-Page Spread & Split-Screen Compare:** Toggle side-by-side 2-page book view or compare two open PDF tabs side-by-side inside the same window.
- **Smart Margin Auto-Crop:** Visually trims empty page margins while keeping text selection, links, and annotations pixel-aligned.
- **Reading Themes:** **Auto (Windows 11 Sync)**, **Light**, **Warm Sepia (Eye-Care)** with warmth slider, and **Dark Mode** with hue-preserving page inversion.
- **Navigation History & Clickable Links:** Click internal TOC/footnote jumps and external URLs directly, then jump back/forward via toolbar arrows, `Alt+Left` / `Alt+Right`, or mouse side buttons.
- **Reading Progress Bar, Color Bookmarks & Study Timer:** Subtle top progress indicator, `Ctrl+D` color-tagged bookmarks, and an optional compact 25m/50m/15m Pomodoro timer.

### Annotations, OCR, Underlining & XP-Pen Stylus
- **Smooth SDF Highlighter (Zero Overlap Mud):** Single-pass rounded-pill & smooth-capsule blending with **10 colors (including Red, Green & Black)** + custom RGB picker.
- **Locked Text-Snap & Freehand Underline:** Hugs text baselines cleanly (locked so dragging selects text instead of moving marks) or draws smooth freehand underlines (`Shift` for straight horizontal lines).
- **Enhanced Windows 11 Neural OCR:** Automatically recognizes scanned pages, dark-background slides, rotated pages, and hybrid watermarked PDFs—powering Text Selection, `Ctrl+C`, Highlight, Underline, and **Read Aloud**.
- **XP-Pen / Windows Ink:** Pressure-sensitive tapered ink, pressure curve & stabilizer sliders, hardware palm rejection, tail/barrel eraser, hover nib ring, and **Radial Quick-Wheel** (`Q` or barrel button).
- **Rich Text, Rich Shapes & Clipboard Images (`Ctrl+V`):** Font family (**Segoe UI / Serif / Mono**), Bold, Italic, Note Card fill; Dashed borders, Soft Fill & Opacity for Rectangles/Circles/Arrows; direct screenshot & image paste via `Ctrl+V`.
- **Permanent Editable Saves:** Recolor or erase both new and previously saved PDF annotations and save atomically (`Ctrl+S` / `Ctrl+Shift+S`), with full Undo/Redo (`Ctrl+Z` / `Ctrl+Y`).

### Library, Sidebar & Power Tools
- **Virtual Folders on Home:** Group books into color-coded folders via drag-and-drop without touching files on disk.
- **Notes Summary Panel & Markdown Export:** Filter all highlights, underlines, and notes by type or color, click to jump, or export structured study notes to `.md`.
- **Page Organizer:** Reorder, rotate, delete pages, insert **Blank / Lined / Grid** XP-Pen note pages, and merge another PDF directly in place.
- **Native Print (`Ctrl+P`), All-Tab Search (`Ctrl+F`), Session Restore, Crash-Safe Recovery, Tear-Off Multi-Window Tabs & Customizable `1`–`9` Shortcuts.**

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `1` – `9` | Switch Floating Quick-Annotation Bar tools (customizable; paused while typing) |
| `Q` | Open / close **XP-Pen Radial Quick-Wheel** at cursor |
| `Ctrl+O` / `Ctrl+W` | Open PDF / Close active tab |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save As |
| `Ctrl+P` | Native Windows Print dialog |
| `Ctrl+F` | Find in current PDF (or toggle **All Tabs**) |
| `Ctrl+D` | Quick bookmark current page |
| `Ctrl+C` / `Ctrl+V` | Copy selected text / Paste clipboard image onto PDF |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+Shift+U` | Start / stop **Read Aloud** |
| `Alt+Left` / `Alt+Right` | Navigate link & jump history Back / Forward |
| `Ctrl + Wheel` / `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Smooth zoom in, zoom out, reset to 100% |
| `PageUp` / `PageDown` / `Home` / `End` | Page navigation |
| `F5` / `F11` | Reload live file from disk / Full Screen |

---

## Building from Source

### Prerequisites
- Windows 10 (19041+) or Windows 11 (x64)
- [Rust stable toolchain](https://rustup.rs/) (MSVC target)
- `bin\pdfium.dll` from [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz)

### Test & Build Installer
```powershell
# Run Rust unit & integration tests
cargo test

# Build single-file distributable installer (release\Rust PDF Reader Setup.exe)
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Installer.ps1 -Version 2.0.0
```

---

## License

Licensed under the [MIT License](LICENSE).
