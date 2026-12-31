## Rust Pdf v3.0.0 for Windows 11 (x64)

Download **`Rust Pdf Setup.exe`** below to install or upgrade on any **Windows 10 / Windows 11 (64-bit)** PC — completely self-contained (**11.3 MB**, zero extra runtimes or admin privileges required).

> **Renamed to `Rust Pdf`** — existing `Rust PDF Reader` v2.0 installations are upgraded and migrated cleanly with automatic shortcut & registry cleanup.

---

### What's New in v3.0.0 (30 Major Stability, GPU Performance, Feature & Aesthetic Upgrades)

#### Stability, Crash Safety & Reliability
- **Isolated PDFium Pre-Flight Crash Sandbox & Panic Shield:** Untrusted or malformed PDFs are validated in an isolated subprocess with a watchdog timeout before loading, and worker panics are caught safely without bringing down the app.
- **Native DirectX 12 / Vulkan / GL (`wgpu`) GPU Backend:** Replaced OpenGL with modern `wgpu` rendering with automatic Windows WARP software fallback and graceful GPU resilience.
- **Zero-Data-Loss Atomic Saves & Rolling Backups:** Every save is re-opened and structurally verified before swapping on disk, writes rolling `.bak.pdf` backups (last 5 saves), retries transient cloud-sync locks (OneDrive/Dropbox/antivirus), and shows an external-modification conflict modal so edits are never overwritten silently.
- **Background Non-Blocking Operations with Cancel:** Heavy Save, Print, Redact, Flatten, Export, Metadata Scrub, and Page Reorganize jobs run off the UI thread with live progress and instant Cancel.
- **Single-Instance Windows Named Pipe IPC:** Opening multiple PDFs from File Explorer merges them cleanly into tabs inside one active window (plus `--new-window` for multi-window workflows).
- **Rotating Session Logs, Crash Mini-Dumps & Diagnostics Modal:** Writes structured logs and `.dmp` mini-dumps on fatal exceptions, plus a 1-click **Diagnostics & Health Check** modal (GPU adapter, RAM/VRAM budget, PDFium, OCR packs, XP-Pen status, and Copy Report).

#### GPU Performance & Memory Efficiency
- **Zero-CPU GPU WGSL Page Shaders:** Hue-preserving Dark Mode, Warm Sepia Eye-Care tinting, and single-pass non-overlapping SDF highlight compositing run directly on the GPU — instant 120 FPS theme switching with zero CPU re-rendering!
- **Byte-Budgeted VRAM LRU & High-Zoom Tiled Rendering:** Enforces a strict hardware-adaptive VRAM budget and renders only visible 2×2 / 3×3 tiles above 2100 px width so 300%–500% zoom stays razor-sharp without RAM spikes.
- **Generation-Cancelled Progressive Streaming & Battery Saver Throttle:** Cancels stale render requests immediately during rapid scrolling and automatically scales back prefetch when Windows Battery Saver is active.
- **Persistent Tiny OCR Disk Cache (50 MB LRU Cap):** Caches compact OCR word bounding boxes keyed by fast file fingerprint so scanned textbooks reopen instantaneously with selectable text.
- **Streaming Regex, Case-Sensitive & Whole-Word Search:** Live streaming search results with clickable match snippets across current or all open tabs.

#### Document, Study & Security Power Features
- **Interactive AcroForm Filling, Reusable XP-Pen Signatures & Digital Signature Inspector:** Fill PDF text fields, checkboxes, radios, and dropdowns live on pages; draw or import reusable handwritten signatures; inspect cryptographic PDF signatures in the Info sidebar.
- **True Permanent Redaction & 1-Click Metadata Scrubber:** Permanently removes underlying text, images, vector paths, and annotations under redaction boxes and burns opaque black bars into the PDF content stream — or strips all Author/Title/Creator metadata in one click.
- **Export Annotated/Bookmarked Pages, Flatten Annotations & Hide All Annotations (`Ctrl+Shift+H`):** Export condensed study-guide PDFs, flatten markup for universal viewer compatibility, or toggle Active Recall mode to hide all highlights/notes cleanly.
- **Collapsible Sticky Notes & Arrow Callout Boxes:** Inline expandable study notes and anchored callout annotations saved directly into the PDF.
- **Inline Define / Dictionary Lookup:** Click **Define** on any selected word for instant offline + online definitions right on the canvas.
- **Built-In Verified SHA-256 GitHub Releases Auto-Updater:** Checks GitHub Releases asynchronously, verifies the `.sha256` checksum before installing, and launches the upgrade in one click.

#### Lightweight Windows 11 Aesthetics
- **Native Windows 11 Mica / Mica Alt / Acrylic Chrome & Accent Sync:** Live DWM material selector, 5 curated Fluent presets (including Windows 11 Accent Sync & OLED True Black), and optional subtle book-cover ambient canvas tinting.
- **Zen Distraction-Free Mode (`F10`), Reading Ruler / Focus Band & Realistic Page Elevation:** Soft 3-layer page drop shadows, curved book-spine gutter shading in Two-Page Spread, and critically damped spring zoom physics (respecting Windows reduced-motion settings).
- **Spotlight Command Palette (`Ctrl+K`), "Continue Reading" Home Hero Card, Floating Mini-Status Capsule, Overlay Page-Thumbnail Scrubber & Tool-Switch Micro-Toasts.**

---

### Screenshots

**Home Library — "Continue Reading" Hero Card & Virtual Folders**
![Rust Pdf Home Library](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/home-library.png)

**GPU Dark Mode, Responsive CommandBar, Floating Quick-Bar & Mini-Status Capsule**
![Rust Pdf Dark Mode Reader](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/dark-mode-reader.png)

**Spotlight Command Palette (`Ctrl+K`)**
![Rust Pdf Spotlight Command Palette](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/command-palette.png)

**XP-Pen Radial Quick-Wheel (`Q` or Stylus Barrel Button)**
![Rust Pdf Radial Quick Wheel](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/xppen-radial-wheel.png)

**Resizable & Customizable Windows 11 Context Menu**
![Rust Pdf Context Menu](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/context-menu.png)
