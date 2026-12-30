//! Native Windows Ink / XP-Pen / Wacom / Surface Pen hardware support via Win32 `WM_POINTER*`.
//!
//! Captures live stylus pressure (0..1024 -> 0.05..=1.0), tilt X/Y, side barrel button
//! (`PEN_FLAG_BARREL`), inverted tail eraser (`PEN_FLAG_ERASER` / `PEN_FLAG_INVERTED`),
//! stylus hover-in-range detection, and hardware palm rejection (`PT_PEN` vs `PT_TOUCH`)
//! transparently while forwarding every message cleanly to `winit`/`eframe`.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Explicit Windows AppUserModelID shared with Start Menu & Desktop shortcuts so Windows 11
/// lets users cleanly Pin to Start & Pin to Taskbar with proper icon grouping.
pub const APP_USER_MODEL_ID: &str = "RustPdfReader.Windows11";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputDevice {
    Mouse = 0,
    Touch = 1,
    Pen = 2,
}

#[derive(Debug, Clone, Copy)]
pub struct PenSnapshot {
    pub device: InputDevice,
    pub in_range: bool,
    pub in_contact: bool,
    pub pressure: f32,
    pub tilt_x: i32,
    pub tilt_y: i32,
    pub barrel_pressed: bool,
    pub eraser_end: bool,
    pub pen_seen_ever: bool,
    pub ms_since_pen: u64,
}

impl PenSnapshot {
    /// True when the active pointer is a real XP-Pen / Windows Ink stylus touching or hovering.
    pub fn is_pen_active(self) -> bool {
        self.device == InputDevice::Pen && (self.in_contact || self.in_range || self.ms_since_pen < 180)
    }

    /// True when a touch event arrived while the stylus is hovering in range or was used within 450 ms.
    pub fn is_palm_touch(self) -> bool {
        self.device == InputDevice::Touch && (self.in_range || self.ms_since_pen < 450)
    }

    /// True when either the inverted tail eraser OR the XP-Pen barrel button (if enabled) requests erasing.
    pub fn wants_stylus_eraser(self, barrel_erases: bool) -> bool {
        self.is_pen_active() && (self.eraser_end || (barrel_erases && self.barrel_pressed))
    }
}

static LAST_DEVICE: AtomicU8 = AtomicU8::new(0);
static PEN_IN_RANGE: AtomicBool = AtomicBool::new(false);
static PEN_IN_CONTACT: AtomicBool = AtomicBool::new(false);
static PEN_PRESSURE_1024: AtomicU32 = AtomicU32::new(640);
static PEN_TILT_X: AtomicI32 = AtomicI32::new(0);
static PEN_TILT_Y: AtomicI32 = AtomicI32::new(0);
static PEN_BARREL: AtomicBool = AtomicBool::new(false);
static PEN_ERASER: AtomicBool = AtomicBool::new(false);
static PEN_SEEN_EVER: AtomicBool = AtomicBool::new(false);
static LAST_PEN_MS: AtomicU64 = AtomicU64::new(0);
static CTRL_V_COUNT: AtomicU32 = AtomicU32::new(0);
static CTRL_C_COUNT: AtomicU32 = AtomicU32::new(0);

/// Returns true if native Win32 `Ctrl+V` was pressed since the last check
/// (bypasses `egui-winit`'s text-only paste handler that swallows `Ctrl+V` for images!).
pub fn take_ctrl_v_pressed() -> bool {
    CTRL_V_COUNT.swap(0, Ordering::AcqRel) > 0
}

/// Returns true if native Win32 `Ctrl+C` was pressed since the last check.
pub fn take_ctrl_c_pressed() -> bool {
    CTRL_C_COUNT.swap(0, Ordering::AcqRel) > 0
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns the latest live XP-Pen / Windows Ink stylus telemetry snapshot.
pub fn pen_snapshot() -> PenSnapshot {
    let dev = match LAST_DEVICE.load(Ordering::Relaxed) {
        1 => InputDevice::Touch,
        2 => InputDevice::Pen,
        _ => InputDevice::Mouse,
    };
    let last_ms = LAST_PEN_MS.load(Ordering::Relaxed);
    let ms_since = if last_ms == 0 {
        u64::MAX
    } else {
        now_ms().saturating_sub(last_ms)
    };
    let p_raw = PEN_PRESSURE_1024.load(Ordering::Relaxed);
    let pressure = (p_raw as f32 / 1024.0).clamp(0.05, 1.0);
    PenSnapshot {
        device: dev,
        in_range: PEN_IN_RANGE.load(Ordering::Relaxed),
        in_contact: PEN_IN_CONTACT.load(Ordering::Relaxed),
        pressure,
        tilt_x: PEN_TILT_X.load(Ordering::Relaxed),
        tilt_y: PEN_TILT_Y.load(Ordering::Relaxed),
        barrel_pressed: PEN_BARREL.load(Ordering::Relaxed),
        eraser_end: PEN_ERASER.load(Ordering::Relaxed),
        pen_seen_ever: PEN_SEEN_EVER.load(Ordering::Relaxed),
        ms_since_pen: ms_since,
    }
}

/// Sets the process AppUserModelID so Windows 11 pins PDF Reader cleanly to Start & Taskbar.
#[cfg(windows)]
pub fn set_windows_app_user_model_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let mut wide: Vec<u16> = APP_USER_MODEL_ID.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

#[cfg(not(windows))]
pub fn set_windows_app_user_model_id() {}

#[cfg(windows)]
mod win_hook {
    use super::*;
    use std::sync::atomic::AtomicIsize;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    use windows_sys::Win32::UI::Input::Pointer::{
        GetPointerPenInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE,
        POINTER_PEN_INFO,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_KEYDOWN, WM_POINTERDOWN,
        WM_POINTERENTER, WM_POINTERLEAVE, WM_POINTERUP, WM_POINTERUPDATE,
    };

    // Win32 POINTER_INPUT_TYPE & PEN_FLAG / PEN_MASK constants
    const PT_TOUCH: i32 = 2;
    const PT_PEN: i32 = 3;
    const PT_MOUSE: i32 = 4;

    const PEN_FLAG_BARREL: u32 = 0x0000_0001;
    const PEN_FLAG_INVERTED: u32 = 0x0000_0002;
    const PEN_FLAG_ERASER: u32 = 0x0000_0004;
    const PEN_MASK_PRESSURE: u32 = 0x0000_0001;
    const PEN_MASK_TILT_X: u32 = 0x0000_0004;
    const PEN_MASK_TILT_Y: u32 = 0x0000_0008;

    static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static HOOKED_HWND: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn pen_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_KEYDOWN => {
                // Capture non-repeat Ctrl+V and Ctrl+C at Win32 level BEFORE egui-winit drops image Ctrl+V!
                let is_repeat = (lparam & (1isize << 30)) != 0;
                if !is_repeat && (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 {
                    if wparam == b'V' as usize {
                        CTRL_V_COUNT.fetch_add(1, Ordering::AcqRel);
                    } else if wparam == b'C' as usize {
                        CTRL_C_COUNT.fetch_add(1, Ordering::AcqRel);
                    }
                }
            }
            WM_POINTERUPDATE | WM_POINTERDOWN | WM_POINTERUP | WM_POINTERENTER
            | WM_POINTERLEAVE => {
                let pointer_id = (wparam & 0xFFFF) as u32;
                let mut ptype: i32 = 0;
                if GetPointerType(pointer_id, &mut ptype) != 0 {
                    match ptype {
                        PT_PEN => {
                            LAST_DEVICE.store(InputDevice::Pen as u8, Ordering::Relaxed);
                            PEN_SEEN_EVER.store(true, Ordering::Relaxed);
                            LAST_PEN_MS.store(now_ms(), Ordering::Relaxed);
                            if msg == WM_POINTERLEAVE {
                                PEN_IN_RANGE.store(false, Ordering::Relaxed);
                                PEN_IN_CONTACT.store(false, Ordering::Relaxed);
                                PEN_BARREL.store(false, Ordering::Relaxed);
                                PEN_ERASER.store(false, Ordering::Relaxed);
                            } else {
                                let mut pen_info: POINTER_PEN_INFO = std::mem::zeroed();
                                if GetPointerPenInfo(pointer_id, &mut pen_info) != 0 {
                                    let pflags = pen_info.pointerInfo.pointerFlags;
                                    let in_range = (pflags & POINTER_FLAG_INRANGE) != 0;
                                    let in_contact = (pflags & POINTER_FLAG_INCONTACT) != 0
                                        && msg != WM_POINTERUP;
                                    PEN_IN_RANGE.store(in_range, Ordering::Relaxed);
                                    PEN_IN_CONTACT.store(in_contact, Ordering::Relaxed);
                                    if (pen_info.penMask & PEN_MASK_PRESSURE) != 0 {
                                        PEN_PRESSURE_1024
                                            .store(pen_info.pressure.clamp(50, 1024), Ordering::Relaxed);
                                    } else {
                                        PEN_PRESSURE_1024.store(640, Ordering::Relaxed);
                                    }
                                    if (pen_info.penMask & PEN_MASK_TILT_X) != 0 {
                                        PEN_TILT_X.store(pen_info.tiltX, Ordering::Relaxed);
                                    }
                                    if (pen_info.penMask & PEN_MASK_TILT_Y) != 0 {
                                        PEN_TILT_Y.store(pen_info.tiltY, Ordering::Relaxed);
                                    }
                                    PEN_BARREL.store(
                                        (pen_info.penFlags & PEN_FLAG_BARREL) != 0,
                                        Ordering::Relaxed,
                                    );
                                    PEN_ERASER.store(
                                        (pen_info.penFlags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED))
                                            != 0,
                                        Ordering::Relaxed,
                                    );
                                }
                            }
                        }
                        PT_TOUCH => {
                            LAST_DEVICE.store(InputDevice::Touch as u8, Ordering::Relaxed);
                        }
                        PT_MOUSE => {
                            LAST_DEVICE.store(InputDevice::Mouse as u8, Ordering::Relaxed);
                            PEN_IN_RANGE.store(false, Ordering::Relaxed);
                            PEN_IN_CONTACT.store(false, Ordering::Relaxed);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }

        let prev = ORIG_WNDPROC.load(Ordering::Acquire);
        if prev != 0 {
            let proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(prev);
            CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam)
        } else {
            0
        }
    }

    pub fn install(hwnd_raw: isize) {
        if hwnd_raw == 0 || HOOKED_HWND.swap(hwnd_raw, Ordering::AcqRel) == hwnd_raw {
            return;
        }
        unsafe {
            let prev = SetWindowLongPtrW(
                hwnd_raw as HWND,
                GWLP_WNDPROC,
                pen_wndproc as *const () as isize,
            );
            if prev != 0 {
                ORIG_WNDPROC.store(prev, Ordering::Release);
            }
        }
    }
}

/// Installs the transparent Windows Ink / XP-Pen `WM_POINTER*` hook onto `hwnd`.
pub fn install_windows_pen_hook(hwnd_raw: isize) {
    #[cfg(windows)]
    win_hook::install(hwnd_raw);
    #[cfg(not(windows))]
    let _ = hwnd_raw;
}
