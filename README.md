<div align="center">

<img src="assets/AppIcon.png" alt="Rust Pdf Icon" width="96" height="96" />

# Rust Pdf `v3.0.0`

**An ultra-fast, crash-safe, native Windows 11 Fluent Design PDF reader & studio built in Rust + DirectX 12 / `wgpu` + Chromium PDFium.**

[![Release](https://img.shields.io/badge/Release-v3.0.0-006B76?style=for-the-badge)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v3.0.0)
[![Language](https://img.shields.io/badge/Built%20with-Rust-DEA584?style=for-the-badge&logo=rust&logoColor=black)](https://www.rust-lang.org/)
[![GPU](https://img.shields.io/badge/GPU-DirectX%2012%20%2F%20wgpu-107C10?style=for-the-badge)](https://wgpu.rs/)
[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-0078D4?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/latest)
[![Installer](https://img.shields.io/badge/Installer-11.3%20MB-15803D?style=for-the-badge)](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v3.0.0/Rust.Pdf.Setup.exe)
[![License: MIT](https://img.shields.io/badge/License-MIT-64748B?style=for-the-badge)](LICENSE)

[**Download Rust Pdf Setup.exe (v3.0.0 — 11.3 MB)**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v3.0.0/Rust.Pdf.Setup.exe) · [**Release Notes**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v3.0.0) · [**Report an Issue**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/issues)

</div>

---

## v3.0.0 vs v2.0.0 vs v1.x — Evolution & Why Rust Pdf Stands Out

**Rust Pdf `v3.0.0`** builds on our native Rust rewrite with a **DirectX 12 / `wgpu` GPU shader pipeline**, **isolated crash sandboxing**, **tiled 500% zoom**, **interactive AcroForm filling**, **true permanent redaction**, **Windows 11 Mica chrome**, and a **Spotlight Command Palette (`Ctrl+K`)** — all inside a single **11.3 MB** zero-dependency installer:

| Category | Legacy `v1.2.0` (C# / .NET 9 / WinUI 3) | `v2.0.0` (Rust + OpenGL) | New **`v3.0.0` (`Rust Pdf` + DirectX 12 / `wgpu`)** |
| :--- | :--- | :--- | :--- |
| **Installer Size** | `71.41 MB` | `8.03 MB` | **`11.3 MB`** (**6.3× smaller** than C#/WinUI 3, zero runtimes) |
| **GPU Rendering & Shaders** | CPU + XAML | OpenGL + CPU pixel loops for Dark/Sepia/SDF | **Native `wgpu` (DX12 / Vulkan / GL + WARP) WGSL Fragment Shaders** — 0% CPU theme switch at 120 FPS |
| **High-Zoom (300–500%) & VRAM** | Full-page bitmaps | Full-page bitmaps | **Byte-budgeted VRAM LRU + 2×2 / 3×3 Tiled Rendering** — crisp 500% zoom with minimal RAM |
| **Stability & Crash Safety** | In-process crashes took down all tabs | Worker thread | **Isolated PDFium pre-flight crash sandbox**, `catch_unwind` shield, crash mini-dumps & Diagnostics modal |
| **Save Integrity & Cloud Locks** | Direct overwrite | Atomic swap | **Post-save structural verification + 5 rolling `.bak.pdf` backups + OneDrive retry + conflict modal** |
| **Windowing & IPC** | Separate processes | Multi-instance | **Single-Instance Windows Named Pipe IPC** (Explorer files merge into tabs cleanly) + `--new-window` |
| **Scanned PDF OCR Speed** | Basic | Enhanced Windows 11 Neural OCR | **Enhanced Neural OCR + persistent 50 MB LRU word-box disk cache** (instant reopen!) |
| **Search Engine** | Substring only | Substring + All Tabs | **Streaming Regex (`.*`), Case-Sensitive & Whole-Word Search** with clickable match snippets |
| **Forms, Signatures & Security** | None | None | **Live AcroForm filling**, **reusable XP-Pen/image Signature Library**, **Digital Signature inspector**, **True Permanent Redaction** & **1-click Metadata Scrubber** |
| **Study & Export Workflows** | Basic TOC | Notes panel + Markdown export | **Export Annotated/Bookmarked Pages**, **Flatten Annotations**, **Hide All Annotations (`Ctrl+Shift+H`)**, **Collapsible Sticky Notes**, **Callout Boxes** & **Inline Define** |
| **Windows 11 Aesthetics** | Standard WinUI | Custom Light/Sepia/Dark | **Live Mica / Mica Alt / Acrylic DWM Chrome**, **Windows 11 Accent Sync**, **5 Curated Palettes (incl. OLED Black)**, **Zen Mode (`F10`)**, **Reading Ruler**, **Page Elevation + Book Spine Gutter**, **Spring Physics**, **"Continue Reading" Hero** & **Spotlight Command Palette (`Ctrl+K`)** |
| **Updates** | Manual GitHub download | Manual GitHub download | **Built-in SHA-256 Verified GitHub Releases Auto-Updater** |

---

## Screenshots

### Home Library — "Continue Reading" Hero Card & Virtual Folders
*Resume your active book in one click with a vector circular completion ring, search your library instantly, and organize books into color-coded Virtual Folders via drag-and-drop without touching live files on disk.*

![Rust Pdf Home Library](docs/screenshots/home-library.png)

### Zero-CPU GPU Dark Mode, Responsive CommandBar & Floating Mini-Status Capsule
*Real-time WGSL GPU Dark Mode & SDF highlight compositing, 4-tab Fluent sidebar (`Contents | Pages | Notes | Info`), battery-aware live status pill, customizable `1`–`9` Floating Quick-Bar, and bottom-right Floating Mini-Status Capsule (`Page X / Y · Zoom · FitW · FitP`).*

![Rust Pdf Dark Mode Reader](docs/screenshots/dark-mode-reader.png)

### Spotlight Command Palette (`Ctrl+K`)
*Fuzzy-search any command, reading theme, Mica material, tool, chapter heading, or `:page` jump without taking your hands off the keyboard.*

![Rust Pdf Spotlight Command Palette](docs/screenshots/command-palette.png)

### XP-Pen Stylus & Radial Quick-Wheel (`Q` or Stylus Barrel Button)
*1024-level Windows Ink pressure sensitivity, custom pressure curve & stabilizer sliders, hardware palm rejection, and a translucent Radial Quick-Wheel right at your pen tip.*

![Rust Pdf Radial Quick Wheel](docs/screenshots/xppen-radial-wheel.png)

### Resizable & Customizable Windows 11 Context Menu
*Context-aware Copy / Define / Highlight / Underline / Read / Recolor / Delete actions, custom quick-text stamps, shortcut badges, and live corner drag-to-resize.*

![Rust Pdf Context Menu](docs/screenshots/context-menu.png)

---

## Technology Stack & Languages Used

- **Core Application — Rust (`edition 2021`, >94% of codebase):** Memory-safe, zero-GC native x64 binary built with [`eframe` / `egui` 0.31](https://github.com/emilk/egui) + [`wgpu` 24](https://wgpu.rs/) (DirectX 12, Vulkan, GL & WARP), LTO-optimized (`opt-level = 3`, `strip = true`), custom WGSL fragment shaders (`src/gpu_shader.rs`), and native Windows 11 DWM Mica/Acrylic chrome (`Segoe UI` + `Segoe Fluent Icons`).
- **PDF Rendering, Forms & Editing Engine — Chromium PDFium (`pdfium-render`):** Isolated pre-flight sandboxing, tiled high-zoom rendering, AcroForm editing, cryptographic signature inspection, true permanent object-level redaction, flattening, metadata scrubbing, and live page organization.
- **Native Windows 11 OS Integrations (`windows` & `windows-sys`):**
  - `DWMWA_SYSTEMBACKDROP_TYPE` (Mica / Mica Alt / Acrylic), Windows 11 Accent Color Sync (`DwmGetColorizationColor`), and `SPI_GETCLIENTAREAANIMATION` reduced-motion support.
  - `WM_POINTER` / Windows Ink API for **XP-Pen** pressure, tilt, barrel button, tail eraser, and palm rejection.
  - `Windows.Media.Ocr.OcrEngine` for on-device **Neural OCR** paired with a persistent 50 MB LRU word-box disk cache.
  - Windows Named Pipes (`\\.\pipe\RustPdfReader_IPC_v3`) for single-instance tab merging, `GetSystemPowerStatus` for Battery Saver throttling, `MiniDumpWriteDump` (`dbghelp.dll`) for crash mini-dumps, SAPI 5 (`ISpVoice`) for Read Aloud, and Win32 `PrintDlgW` + GDI 300-DPI printing.
- **Self-Contained Graphical Installer — Lightweight C# / WinForms wrapper (`installer/SetupProgram.cs`):** Compiles directly via Windows' built-in `.NET Framework` compiler into a single **11.3 MB** zero-prerequisite `Rust Pdf Setup.exe` with Desktop & pinnable Start Menu shortcuts and clean upgrade migration.

---

## Download & Install

To install on any **Windows 10 / Windows 11 (64-bit)** PC — **no runtimes or administrator privileges required**:

1. Download [**`Rust Pdf Setup.exe`**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/download/v3.0.0/Rust.Pdf.Setup.exe) from the [**v3.0.0 Release**](https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/tag/v3.0.0).
2. Run **`Rust Pdf Setup.exe`** and click **Install**.
   - Installs per-user into `%LOCALAPPDATA%\Programs\Rust Pdf`.
   - Creates **Desktop** and **Start Menu** shortcuts (pinnable to Start and Taskbar via `RustPdf.Windows11`).
   - Registers **Rust Pdf** in Windows **Open with**, **Default apps** for `.pdf`, and **Settings → Apps → Installed apps** with a clean 1-click uninstaller.
   - Future releases can be installed in 1 click directly from inside **Rust Pdf** via the SHA-256 verified built-in auto-updater.

Silent install / uninstall:
```powershell
# Silent install
.\"Rust Pdf Setup.exe" --silent

# Silent uninstall
"$env:LOCALAPPDATA\Programs\Rust Pdf\Uninstall Rust Pdf.exe" --silent
```

---

## Complete Feature Overview

### Stability, GPU Engine & Performance
- **Isolated PDFium Crash Sandbox, Panic Shield & Crash Mini-Dumps:** Pre-flights untrusted PDFs in a sandboxed subprocess, catches panics gracefully, writes rotating logs + `.dmp` files, and exposes a 1-click **Diagnostics & Health Check** dialog.
- **DirectX 12 / `wgpu` WGSL GPU Shaders:** Instant 120 FPS Hue-Preserving Dark Mode, Warm Sepia Eye-Care tinting, and single-pass non-overlapping SDF highlight compositing directly on the GPU.
- **Byte-Budgeted VRAM LRU & Tiled High-Zoom Rendering:** Crisp 300%–500% zoom via 2×2 / 3×3 viewport tiles with automatic VRAM budget capping and generation-cancelled progressive rendering.
- **Verified Atomic Saves, Rolling Backups & Conflict Protection:** Verifies every written PDF before replacing disk files, keeps 5 rolling `.bak.pdf` backups, retries cloud-sync locks, and warns before overwriting external edits.
- **Single-Instance Named Pipe IPC & Battery Saver Auto-Throttle:** Explorer multi-file opens merge into one window, and background prefetch throttles gracefully on battery saver.

### Forms, Security, Annotations & XP-Pen Stylus
- **Interactive AcroForm Filling, Reusable Signatures & Digital Signature Inspector:** Fill forms directly on pages, stamp saved XP-Pen handwritten or PNG signatures, and inspect cryptographic signatures.
- **True Permanent Redaction & 1-Click Metadata Scrubber:** Strips underlying text/images/vectors permanently and burns opaque black bars, or scrubs all document metadata cleanly.
- **Smooth SDF Highlighter + Locked Text-Snap & Freehand Underline:** 10 colors (including **Red, Green & Black**) + custom RGB picker, zero overlap double-darkening, and locked text-snap that never shifts when dragging.
- **Collapsible Sticky Notes, Arrow Callout Boxes, Rich Shapes & Clipboard Images (`Ctrl+V`).**
- **Enhanced Neural OCR + Persistent Disk Cache & Inline Define:** Instant reopen of scanned textbooks plus 1-click **Define** dictionary popovers on any selected word.
- **Export Annotated/Bookmarked Pages, Flatten Annotations, Hide All Annotations (`Ctrl+Shift+H`) & Markdown Study Export.**
- **XP-Pen / Windows Ink:** 1024-level pressure curve, stabilizer slider, hardware palm rejection, tail/barrel eraser, hover nib ring, and **Radial Quick-Wheel (`Q`)**.

### Windows 11 Aesthetics & Navigation
- **Windows 11 Mica / Mica Alt / Acrylic Chrome, Accent Sync, 5 Curated Palettes (incl. OLED Black) & Subtle Ambient Cover Tint.**
- **Spotlight Command Palette (`Ctrl+K`), Zen Distraction-Free Mode (`F10`), Reading Ruler / Focus Band & Overlay Page-Thumbnail Scrubber.**
- **Two-Page Spread (with curved book-spine gutter), Split-Screen Compare, Smart Margin Auto-Crop, Streaming Regex Search, Page Organizer, Study Timer & Virtual Library Folders.**

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Open **Spotlight Command Palette** (commands, themes, chapters, `:page`) |
| `F10` | Toggle **Zen Distraction-Free Mode** |
| `Ctrl+Shift+H` | **Hide / Show All Annotations** (Active Recall study mode) |
| `1` – `9` | Switch Floating Quick-Annotation Bar tools (customizable; paused while typing) |
| `Q` | Open / close **XP-Pen Radial Quick-Wheel** at cursor |
| `Ctrl+O` / `Ctrl+W` | Open PDF / Close active tab |
| `Ctrl+S` / `Ctrl+Shift+S` | Save (verified atomic + rolling backup) / Save As |
| `Ctrl+P` | Native Windows Print dialog (background non-blocking) |
| `Ctrl+F` | Streaming Find (Case-Sensitive, Whole Word, Regex `.*`, All Tabs) |
| `Ctrl+D` | Quick bookmark current page |
| `Ctrl+C` / `Ctrl+V` | Copy selected text / Paste clipboard image onto PDF |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+Shift+U` | Start / stop **Read Aloud** |
| `Alt+Left` / `Alt+Right` | Navigate link & jump history Back / Forward |
| `Ctrl + Wheel` / `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Spring-animated smooth zoom in, zoom out, reset to 100% |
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

# Build single-file distributable installer (release\Rust Pdf Setup.exe)
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Installer.ps1 -Version 3.0.0
```

---

## License

Licensed under the [MIT License](LICENSE).
