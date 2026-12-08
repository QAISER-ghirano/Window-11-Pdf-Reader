## PDF Reader v1.2.0 for Windows 11 (x64)

Download **`PDF Reader Setup.exe`** below to install or upgrade on any **Windows 10 / Windows 11 (64-bit)** PC — 100% self-contained with no extra runtimes or admin privileges required.

---

### What's New in v1.2.0

- **Home UI Library & Fast Local Book Indexing**
  - New Windows 11 Fluent **Home** dashboard (and 1-click **Home** button in the toolbar) showing recent & indexed PDF book cards with rendered cover previews, page counts, file sizes, last-read page, `Indexed` badges, search filtering, pinning, and cache management.
  - On first open, PDF Reader indexes page dimensions, bookmarks, full-page text, cover thumbnail, and warm page rendering in the background (with a subtle bottom-left progress pill) and saves the compressed index & cache to RAM + disk.
  - On the **2nd+ open**, large PDF books load, render, and `Ctrl+F` search almost instantaneously (automatically re-indexing if the PDF file changes).

- **Resizable Contents / Pages / Security Side Pane + Editable Table of Contents**
  - Drag the right edge of the **Contents / Bookmarks / Pages / Security** side pane to resize it smoothly (`220–560 px`, width remembered across sessions).
  - Full **Add, Edit, Reorder, and Remove** support for Table of Contents / Bookmarks via the new inline toolbar and right-click menu (add top-level sections or sub-sections, edit titles & target page numbers, move up/down, or remove — persisted per PDF).

- **Floating Quick-Tool Bar: Write on PDF + Keyboard Number Shortcuts (`1`–`9`)**
  - Added **Write on PDF (`9`)** directly to the floating menu bar alongside **Select (`1`)**, **Highlighter 1 (`2`)**, **Highlighter 2 (`3`)**, **Pen 1 (`4`)**, **Pen 2 (`5`)**, **Eraser (`6`)**, **Rectangle (`7`)**, and **Arrow (`8`)**.
  - Press **`1`–`9`** anytime while viewing/annotating to switch tools instantly — strictly guarded so number shortcuts **never** trigger while typing inside **Write on PDF**, Search, Page Jump, Sticky Notes, Forms, TOC editing, or any dialog.

- **Resizable & Fully Editable Right-Click Context Menu**
  - Drag the bottom-right corner grip on the right-click page menu to resize width & height live, or open **Edit, add or remove items...** to add/remove any built-in action or custom quick-text stamp and adjust text scale.

---

### Reliability & Testing
- All **13/13 Core PDFium integration tests** pass, including new automated coverage for `PdfLibraryIndexService` indexing, cold-start cached reopening, cover thumbnail caching, and indexed search acceleration.

---

### Screenshots

**Home UI Library & Local Book Indexing**
![PDF Reader Home Library](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/home-library.png)

**Floating Quick-Annotation Bar (`1`–`9`) & Bottom-Right Zoom Bar**
![PDF Reader Floating Bar](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/reader-floating-bar.png)

**Resizable Contents / Bookmarks / Pages / Security Side Pane**
![PDF Reader Resizable Contents Sidebar](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/contents-sidebar.png)

**Dark Mode & Hue-Preserving Page Inversion**
![PDF Reader Dark Mode](https://raw.githubusercontent.com/QAISER-ghirano/Window-11-Pdf-Reader/main/docs/screenshots/dark-mode-reader.png)
