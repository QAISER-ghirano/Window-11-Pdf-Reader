//! Multi-format Windows Clipboard image & text helper.
//!
//! Supports ALL common Windows image copy sources when pressing `Ctrl+V`:
//! 1. `arboard` (`CF_DIB` / `CF_DIBV5` — Snipping Tool `Win+Shift+S`, PrintScreen, Paint, browsers)
//! 2. Registered `"PNG"` clipboard format (Chrome/Edge/Figma/Photoshop direct PNG paste)
//! 3. `CF_HDROP` (`Ctrl+C` on `.png`/`.jpg`/`.jpeg`/`.bmp`/`.webp` image files in File Explorer!)
//! 4. Raw `CF_DIB` BMP fallback decoder (handles unusual DIB headers `arboard` may reject)

use std::io::Cursor;
use std::path::PathBuf;

pub struct ClipboardImageResult {
    pub width_px: u32,
    pub height_px: u32,
    pub png_bytes: Vec<u8>,
}

/// Copies plain text to the Windows clipboard cleanly.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    cb.set_text(text.to_string())
        .map_err(|e| format!("Could not copy text: {e}"))
}

/// Reads an image from the Windows clipboard across ALL formats (Snipping Tool, browsers, File Explorer, Paint).
pub fn read_clipboard_image() -> Result<ClipboardImageResult, String> {
    // 1. Try native Win32 "PNG" format first (preserves full alpha transparency cleanly!)
    #[cfg(windows)]
    if let Some(res) = read_win32_png_format() {
        return Ok(res);
    }

    // 2. Try arboard standard image (CF_DIB / CF_DIBV5 — Snipping Tool, PrintScreen, Paint, Office)
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(img_data) = cb.get_image() {
            let w = img_data.width as u32;
            let h = img_data.height as u32;
            if let Some(rgba) = image::RgbaImage::from_raw(w, h, img_data.bytes.into_owned()) {
                if let Some(png_bytes) = encode_rgba_png(&rgba) {
                    return Ok(ClipboardImageResult {
                        width_px: w,
                        height_px: h,
                        png_bytes,
                    });
                }
            }
        }
    }

    // 3. Try native Win32 CF_DIB BMP wrapper fallback
    #[cfg(windows)]
    if let Some(res) = read_win32_dib_fallback() {
        return Ok(res);
    }

    // 4. Try native Win32 CF_HDROP (copied image file from Windows File Explorer!)
    #[cfg(windows)]
    if let Some(res) = read_win32_hdrop_image() {
        return Ok(res);
    }

    // 5. If clipboard holds a local path to an image file as text, load it!
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(text) = cb.get_text() {
            let trimmed = text.trim().trim_matches('"');
            let p = PathBuf::from(trimmed);
            if p.is_file() && is_image_extension(&p) {
                if let Some(res) = load_image_file_as_png(&p) {
                    return Ok(res);
                }
            }
        }
    }

    Err("Clipboard has no image — take a screenshot (Win+Shift+S), copy an image, or copy an image file first".into())
}

fn encode_rgba_png(rgba: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut png_bytes = Vec::new();
    let mut cursor = Cursor::new(&mut png_bytes);
    image::DynamicImage::ImageRgba8(rgba.clone())
        .write_to(&mut cursor, image::ImageFormat::Png)
        .ok()?;
    Some(png_bytes)
}

fn decode_image_bytes_as_png(bytes: &[u8]) -> Option<ClipboardImageResult> {
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let png_bytes = encode_rgba_png(&rgba)?;
    Some(ClipboardImageResult {
        width_px: w,
        height_px: h,
        png_bytes,
    })
}

fn load_image_file_as_png(path: &std::path::Path) -> Option<ClipboardImageResult> {
    let bytes = std::fs::read(path).ok()?;
    decode_image_bytes_as_png(&bytes)
}

fn is_image_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp" | "webp" | "ico"
            )
        })
        .unwrap_or(false)
}

#[cfg(windows)]
fn read_win32_png_format() -> Option<ClipboardImageResult> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    let fmt_name: Vec<u16> = "PNG\0".encode_utf16().collect();
    unsafe {
        let fmt = RegisterClipboardFormatW(fmt_name.as_ptr());
        if fmt == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut result = None;
        let handle = GetClipboardData(fmt);
        if !handle.is_null() {
            let size = GlobalSize(handle);
            let ptr = GlobalLock(handle) as *const u8;
            if !ptr.is_null() && size > 8 {
                let slice = std::slice::from_raw_parts(ptr, size);
                result = decode_image_bytes_as_png(slice);
            }
            if !ptr.is_null() {
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        result
    }
}

#[cfg(windows)]
fn read_win32_dib_fallback() -> Option<ClipboardImageResult> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_DIB: u32 = 8;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut result = None;
        let handle = GetClipboardData(CF_DIB);
        if !handle.is_null() {
            let size = GlobalSize(handle);
            let ptr = GlobalLock(handle) as *const u8;
            if !ptr.is_null() && size >= 40 {
                let dib = std::slice::from_raw_parts(ptr, size);
                let header_sz = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
                let bpp = u16::from_le_bytes([dib[14], dib[15]]);
                let comp = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
                let clr_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]) as usize;
                let palette_bytes = if clr_used > 0 {
                    clr_used * 4
                } else if bpp <= 8 {
                    (1usize << bpp) * 4
                } else if comp == 3 && header_sz == 40 {
                    12
                } else {
                    0
                };
                let pixel_offset = 14 + header_sz + palette_bytes;
                let total_size = 14 + size;
                let mut bmp = Vec::with_capacity(total_size);
                bmp.extend_from_slice(b"BM");
                bmp.extend_from_slice(&(total_size as u32).to_le_bytes());
                bmp.extend_from_slice(&0u32.to_le_bytes());
                bmp.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
                bmp.extend_from_slice(dib);
                result = decode_image_bytes_as_png(&bmp);
            }
            if !ptr.is_null() {
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        result
    }
}

#[cfg(windows)]
fn read_win32_hdrop_image() -> Option<ClipboardImageResult> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;

    const CF_HDROP: u32 = 15;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut path_found: Option<PathBuf> = None;
        let handle = GetClipboardData(CF_HDROP);
        if !handle.is_null() {
            let count = DragQueryFileW(handle as _, u32::MAX, std::ptr::null_mut(), 0);
            for i in 0..count.min(8) {
                let len = DragQueryFileW(handle as _, i, std::ptr::null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(handle as _, i, buf.as_mut_ptr(), len + 1);
                    let s = String::from_utf16_lossy(&buf[..len as usize]);
                    let p = PathBuf::from(s);
                    if p.is_file() && is_image_extension(&p) {
                        path_found = Some(p);
                        break;
                    }
                }
            }
        }
        CloseClipboard();
        path_found.and_then(|p| load_image_file_as_png(&p))
    }
}
