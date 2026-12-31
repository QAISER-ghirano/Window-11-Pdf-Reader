//! Native Windows 11 System Services:
//! - Hardware RAM detection (`GlobalMemoryStatusEx`) for adaptive page prefetching & LRU texture budget
//! - Windows 11 System Light/Dark Auto-Sync (`AppsUseLightTheme` registry query)
//! - Native Windows Print Dialog + GDI 300-DPI bitmap printing (`PrintDlgW` / `StartDocW` / `StretchDIBits`)
//! - Shell URL launcher, File Explorer reveal, and Multi-Window Tab Tear-Off spawning.

use std::path::Path;

/// Detected system RAM and dynamically scaled pre-rendering + strict VRAM byte budget (#3, #10).
#[derive(Debug, Clone, Copy)]
pub struct HardwareCacheProfile {
    pub total_ram_gb: f32,
    pub avail_ram_gb: f32,
    /// Number of pages to silently pre-render ahead AND behind the current page when idle.
    pub prefetch_ahead: usize,
    pub prefetch_behind: usize,
    /// Max high-DPI page textures retained in fallback LRU cache per open PDF tab.
    pub texture_lru_pages: usize,
    /// Strict byte-budgeted GPU VRAM cap (#3) preventing OOM on 400–500% zoom or A0 blueprints.
    pub vram_budget_bytes: usize,
}

impl HardwareCacheProfile {
    pub fn detect() -> Self {
        let (total_gb, avail_gb) = query_system_ram_gb();
        let (ahead, behind, lru_pages, vram_mb) = if total_gb >= 30.0 {
            (6, 3, 96, 640usize)
        } else if total_gb >= 15.0 {
            (4, 2, 56, 448usize)
        } else if total_gb >= 7.5 {
            (2, 1, 30, 320usize)
        } else {
            (1, 1, 16, 192usize)
        };
        let (ahead, behind, lru_pages, vram_mb) = if avail_gb > 0.1 && avail_gb < 1.5 {
            (1, 1, lru_pages.min(18), vram_mb.min(192))
        } else {
            (ahead, behind, lru_pages, vram_mb)
        };
        Self {
            total_ram_gb: total_gb,
            avail_ram_gb: avail_gb,
            prefetch_ahead: ahead,
            prefetch_behind: behind,
            texture_lru_pages: lru_pages,
            vram_budget_bytes: vram_mb * 1024 * 1024,
        }
    }

    /// Power-aware effective prefetch window: pauses on Battery Saver, reduces on battery (#10).
    pub fn effective_prefetch(&self, power: crate::win_stability::PowerStatus, throttle_enabled: bool) -> (usize, usize) {
        if throttle_enabled && power.battery_saver {
            (0, 0)
        } else if throttle_enabled && power.on_battery {
            (self.prefetch_ahead.min(1), 0)
        } else {
            (self.prefetch_ahead, self.prefetch_behind)
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "{:.0} GB RAM ({:.1} GB free) · +{} / -{} prefetch · {} MB VRAM cap",
            self.total_ram_gb.max(4.0),
            self.avail_ram_gb.max(0.1),
            self.prefetch_ahead,
            self.prefetch_behind,
            self.vram_budget_bytes / (1024 * 1024)
        )
    }
}

#[cfg(windows)]
fn query_system_ram_gb() -> (f32, f32) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) != 0 {
            let gb = 1024.0_f64 * 1024.0 * 1024.0;
            return (
                (status.ullTotalPhys as f64 / gb) as f32,
                (status.ullAvailPhys as f64 / gb) as f32,
            );
        }
    }
    (8.0, 4.0)
}

#[cfg(not(windows))]
fn query_system_ram_gb() -> (f32, f32) {
    (16.0, 8.0)
}

/// Returns `true` if Windows 11 is currently configured for Light App Theme (`AppsUseLightTheme == 1`).
#[cfg(windows)]
pub fn detect_windows_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let val_name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            let mut val: u32 = 1;
            let mut val_type: u32 = 0;
            let mut val_size: u32 = std::mem::size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                std::ptr::null(),
                &mut val_type,
                &mut val as *mut u32 as *mut u8,
                &mut val_size,
            ) == 0
                && val_type == REG_DWORD;
            RegCloseKey(hkey);
            if ok {
                return val != 0;
            }
        }
    }
    true
}

#[cfg(not(windows))]
pub fn detect_windows_light_theme() -> bool {
    true
}

/// Opens an external URL (`https://...`) in the user's default browser.
#[cfg(windows)]
pub fn open_external_url(url: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("mailto:")) {
        return;
    }
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_external_url(_url: &str) {}

/// Reveals a local file inside Windows File Explorer (`/select,"..."`).
#[cfg(windows)]
pub fn reveal_in_explorer(path: &Path) {
    let arg = format!("/select,\"{}\"", path.display());
    let _ = std::process::Command::new("explorer.exe").arg(arg).spawn();
}

#[cfg(not(windows))]
pub fn reveal_in_explorer(_path: &Path) {}

/// Spawns a separate independent `Rust Pdf` window opening `path` at `page_index` (Tear-Off Tab!).
pub fn spawn_new_window(path: &Path, page_index: usize) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Current exe unavailable: {e}"))?;
    std::process::Command::new(exe)
        .arg("--new-window")
        .arg(path)
        .arg("--page")
        .arg((page_index + 1).to_string())
        .spawn()
        .map_err(|e| format!("Could not open new window: {e}"))?;
    Ok(())
}

/// Native Windows Print Dialog selection result.
#[derive(Debug, Clone)]
pub struct PrintJobSelection {
    pub pages: Vec<usize>,
    pub hdc_raw: isize,
}

/// Opens the native Windows Print Dialog (`PrintDlgW`) and returns the chosen printer DC & 0-indexed pages.
/// Caller MUST pass the returned `hdc_raw` to `print_rgba_pages_to_dc` (or delete it).
#[cfg(windows)]
pub fn show_native_print_dialog(
    hwnd_raw: isize,
    page_count: usize,
    current_page: usize,
) -> Result<Option<PrintJobSelection>, String> {
    use windows_sys::Win32::Graphics::Gdi::DeleteDC;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        PrintDlgW, PD_ALLPAGES, PD_NOSELECTION, PD_PAGENUMS, PD_RETURNDC, PRINTDLGW,
    };

    if page_count == 0 {
        return Ok(None);
    }

    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = hwnd_raw as *mut core::ffi::c_void;
        pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_ALLPAGES;
        pd.nFromPage = (current_page + 1).clamp(1, page_count) as u16;
        pd.nToPage = (current_page + 1).clamp(1, page_count) as u16;
        pd.nMinPage = 1;
        pd.nMaxPage = page_count.min(u16::MAX as usize) as u16;
        pd.nCopies = 1;

        if PrintDlgW(&mut pd) == 0 {
            if !pd.hDC.is_null() {
                DeleteDC(pd.hDC);
            }
            return Ok(None); // User clicked Cancel
        }
        if pd.hDC.is_null() {
            return Err("Printer device context could not be created.".into());
        }

        let pages: Vec<usize> = if (pd.Flags & PD_PAGENUMS) != 0 {
            let from = (pd.nFromPage as usize).clamp(1, page_count) - 1;
            let to = (pd.nToPage as usize).clamp(from + 1, page_count) - 1;
            (from..=to).collect()
        } else {
            (0..page_count).collect()
        };

        Ok(Some(PrintJobSelection {
            pages,
            hdc_raw: pd.hDC as isize,
        }))
    }
}

#[cfg(not(windows))]
pub fn show_native_print_dialog(
    _hwnd_raw: isize,
    _page_count: usize,
    _current_page: usize,
) -> Result<Option<PrintJobSelection>, String> {
    Err("Native Windows printing is only supported on Windows.".into())
}

/// Prints pre-rendered RGBA page bitmaps directly to the Windows GDI printer DC and frees `hdc_raw`.
#[cfg(windows)]
pub fn print_rgba_pages_to_dc(
    hdc_raw: isize,
    doc_title: &str,
    pages: &[(usize, usize, Vec<u8>)],
) -> Result<usize, String> {
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteDC, GetDeviceCaps, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HALFTONE, HORZRES, SRCCOPY, VERTRES,
    };
    use windows_sys::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};

    if hdc_raw == 0 {
        return Err("Invalid printer DC".into());
    }
    let hdc = hdc_raw as *mut core::ffi::c_void;

    unsafe {
        let title_w: Vec<u16> = doc_title.encode_utf16().chain(std::iter::once(0)).collect();
        let mut di: DOCINFOW = std::mem::zeroed();
        di.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
        di.lpszDocName = title_w.as_ptr();

        if StartDocW(hdc, &di) <= 0 {
            DeleteDC(hdc);
            return Err("Could not start Windows print job.".into());
        }

        let dev_w = GetDeviceCaps(hdc, HORZRES as i32).max(1);
        let dev_h = GetDeviceCaps(hdc, VERTRES as i32).max(1);
        SetStretchBltMode(hdc, HALFTONE as i32);

        let mut printed = 0usize;
        for (w, h, rgba) in pages {
            if *w == 0 || *h == 0 || rgba.len() < w * h * 4 {
                continue;
            }
            if StartPage(hdc) <= 0 {
                break;
            }

            // Convert RGBA -> top-down BGRA for Windows GDI StretchDIBits
            let mut bgra = vec![0u8; w * h * 4];
            for (src, dst) in rgba.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: *w as i32,
                biHeight: -(*h as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: bgra.len() as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };

            // Aspect-preserving centered fit on physical printer page
            let scale = (dev_w as f64 / *w as f64).min(dev_h as f64 / *h as f64);
            let dst_w = ((*w as f64) * scale).round() as i32;
            let dst_h = ((*h as f64) * scale).round() as i32;
            let dst_x = (dev_w - dst_w) / 2;
            let dst_y = (dev_h - dst_h) / 2;

            StretchDIBits(
                hdc,
                dst_x,
                dst_y,
                dst_w,
                dst_h,
                0,
                0,
                *w as i32,
                *h as i32,
                bgra.as_ptr() as *const core::ffi::c_void,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );

            EndPage(hdc);
            printed += 1;
        }

        EndDoc(hdc);
        DeleteDC(hdc);
        Ok(printed)
    }
}

#[cfg(not(windows))]
pub fn print_rgba_pages_to_dc(
    _hdc_raw: isize,
    _doc_title: &str,
    _pages: &[(usize, usize, Vec<u8>)],
) -> Result<usize, String> {
    Err("Native printing unavailable.".into())
}
