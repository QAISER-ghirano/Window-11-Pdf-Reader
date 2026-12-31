//! Stability, Crash-Safe Fault Isolation (#1), Single-Instance Named Pipe IPC (#6),
//! Rotating Diagnostics & Mini-Dumps (#7), Battery Saver Awareness (#10), and Windows System Queries (#20, #23).

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const MAX_LOG_FILES: usize = 5;
const MAX_RING_LINES: usize = 200;

#[cfg(windows)]
const IPC_PIPE_NAME: &str = r"\\.\pipe\RustPdfReader_IPC_v3";

static LOG_RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static LOG_FILE_PATH: OnceLock<PathBuf> = OnceLock::new();
static STABILITY_INIT: OnceLock<()> = OnceLock::new();

pub fn app_data_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("PdfReaderRust")
}

pub fn logs_dir() -> PathBuf {
    app_data_root().join("logs")
}

pub fn backups_dir() -> PathBuf {
    app_data_root().join("backups")
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn prune_old_files(dir: &Path, prefix: &str, ext: &str, keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut matched: Vec<(u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            if name.starts_with(prefix) && name.ends_with(ext) {
                let mtime = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                Some((mtime, p))
            } else {
                None
            }
        })
        .collect();
    matched.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_path) in matched.into_iter().skip(keep) {
        let _ = fs::remove_file(old_path);
    }
}

fn write_log_line(level: &str, msg: &str) {
    let line = format!("[{}][{}] {}", epoch_secs(), level, msg);
    if let Ok(mut ring) = LOG_RING
        .get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_RING_LINES)))
        .lock()
    {
        if ring.len() >= MAX_RING_LINES {
            ring.pop_front();
        }
        ring.push_back(line.clone());
    }
    if let Some(path) = LOG_FILE_PATH.get() {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn log_info(msg: impl AsRef<str>) {
    write_log_line("INFO", msg.as_ref());
}

pub fn log_warn(msg: impl AsRef<str>) {
    write_log_line("WARN", msg.as_ref());
}

pub fn log_error(msg: impl AsRef<str>) {
    write_log_line("ERROR", msg.as_ref());
}

pub fn recent_log_lines() -> Vec<String> {
    LOG_RING
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .map(|r| r.iter().cloned().collect())
        .unwrap_or_default()
}

/// Initializes rotating logs, Rust panic hook, and Windows SEH/VEH mini-dump handler (#1, #7).
pub fn init_stability_and_logging() {
    STABILITY_INIT.get_or_init(|| {
        let ldir = logs_dir();
        let _ = fs::create_dir_all(&ldir);
        let _ = fs::create_dir_all(backups_dir());
        prune_old_files(&ldir, "app_", ".log", MAX_LOG_FILES.saturating_sub(1));
        prune_old_files(&ldir, "crash_", ".dmp", MAX_LOG_FILES);

        let log_path = ldir.join(format!("app_{}.log", epoch_secs()));
        let _ = LOG_FILE_PATH.set(log_path);
        log_info("Rust Pdf v3.0.0 starting up");

        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let loc = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".into());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".into()
            };
            log_error(format!("PANIC at {loc}: {payload}"));
            prev_hook(info);
        }));

        #[cfg(windows)]
        install_windows_veh_minidump();
    });
}

#[cfg(windows)]
fn install_windows_veh_minidump() {
    use windows_sys::Win32::Foundation::{
        CloseHandle, EXCEPTION_ACCESS_VIOLATION, EXCEPTION_ILLEGAL_INSTRUCTION,
        EXCEPTION_INT_DIVIDE_BY_ZERO, EXCEPTION_STACK_OVERFLOW, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
    };

    #[repr(C)]
    struct MinidumpExceptionInformation {
        thread_id: u32,
        exception_pointers: *mut EXCEPTION_POINTERS,
        client_pointers: i32,
    }

    type MiniDumpWriteDumpFn = unsafe extern "system" fn(
        hprocess: HANDLE,
        process_id: u32,
        hfile: HANDLE,
        dump_type: u32,
        exception_param: *const MinidumpExceptionInformation,
        user_stream_param: *const core::ffi::c_void,
        callback_param: *const core::ffi::c_void,
    ) -> i32;

    unsafe extern "system" fn veh_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
        if info.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let rec = (*info).ExceptionRecord;
        if rec.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        let code = (*rec).ExceptionCode;
        let is_fatal = code == EXCEPTION_ACCESS_VIOLATION
            || code == EXCEPTION_STACK_OVERFLOW
            || code == EXCEPTION_ILLEGAL_INSTRUCTION
            || code == EXCEPTION_INT_DIVIDE_BY_ZERO;
        if !is_fatal {
            return EXCEPTION_CONTINUE_SEARCH;
        }

        let dmp_path = logs_dir().join(format!("crash_{}.dmp", epoch_secs()));
        let wide_path: Vec<u16> = dmp_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hfile = CreateFileW(
            wide_path.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ,
            std::ptr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if hfile != INVALID_HANDLE_VALUE && !hfile.is_null() {
            let dbghelp_w: Vec<u16> = "dbghelp.dll\0".encode_utf16().collect();
            let hmod = LoadLibraryW(dbghelp_w.as_ptr());
            if !hmod.is_null() {
                if let Some(proc_ptr) =
                    GetProcAddress(hmod, b"MiniDumpWriteDump\0".as_ptr())
                {
                    let write_dump: MiniDumpWriteDumpFn = std::mem::transmute(proc_ptr);
                    let exc = MinidumpExceptionInformation {
                        thread_id: GetCurrentThreadId(),
                        exception_pointers: info,
                        client_pointers: 0,
                    };
                    // MiniDumpNormal = 0
                    let _ = write_dump(
                        GetCurrentProcess(),
                        GetCurrentProcessId(),
                        hfile,
                        0,
                        &exc,
                        std::ptr::null(),
                        std::ptr::null(),
                    );
                }
            }
            CloseHandle(hfile);
        }

        EXCEPTION_CONTINUE_SEARCH
    }

    unsafe {
        // Call last (0) so normal internal/structured exception handlers run first
        AddVectoredExceptionHandler(0, Some(veh_handler));
    }
}

// =========================================================================
// 1. ISOLATED SUBPROCESS PDF PRE-FLIGHT SANDBOX (#1)
// =========================================================================

#[derive(Debug, Clone)]
pub enum SandboxProbeResult {
    Safe,
    PasswordRequired,
    OpenError(String),
    Crashed(String),
}

/// Runs inside the isolated `--pdf-sandbox-probe <path>` child process.
/// Verifies PDFium can parse and render page 0 without a native C++ segfault/access violation.
pub fn run_sandbox_probe_child(path: &Path) -> i32 {
    let password = std::env::var("RUST_PDF_PROBE_PWD").ok();
    let pdfium = match crate::pdf_engine::bind_pdfium() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 3;
        }
    };
    let load_res = if password.is_none() {
        pdfium.load_pdf_from_file(path, None)
    } else {
        match fs::read(path) {
            Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
            Err(e) => {
                eprintln!("I/O read error: {e}");
                return 3;
            }
        }
    };
    match load_res {
        Ok(mut doc) => {
            if doc.pages().len() == 0 {
                eprintln!("PDF contains 0 pages.");
                return 3;
            }
            // Light 96px smoke render of page 0 to catch corrupted font/stream crashes inside the child
            let _ = crate::pdf_engine::render_open_doc_page_with_meta(
                &mut doc,
                0,
                96,
                0,
                crate::pdf_engine::PageTintMode::Light,
                &[],
                &[],
                false,
            );
            0
        }
        Err(pdfium_render::prelude::PdfiumError::PdfiumLibraryInternalError(
            pdfium_render::prelude::PdfiumInternalError::PasswordError,
        )) => 2,
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

/// Spawns an isolated child probe process with a 6s watchdog timeout before opening an untrusted PDF.
/// If `pdfium.dll` crashes natively on a malformed file, only the child dies — all open tabs survive!
pub fn probe_pdf_in_sandbox(path: &Path, password: Option<&str>) -> SandboxProbeResult {
    let Ok(exe) = std::env::current_exe() else {
        return SandboxProbeResult::Safe;
    };
    // Skip sandbox probe in unit-test binaries (`deps/pdf_reader_rust-*.exe`)
    if let Some(name) = exe.file_name().and_then(|s| s.to_str()) {
        if !name.to_lowercase().contains("pdfreader")
            && !name.to_lowercase().contains("rust pdf")
        {
            return SandboxProbeResult::Safe;
        }
    }

    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--pdf-sandbox-probe")
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    if let Some(pwd) = password {
        cmd.env("RUST_PDF_PROBE_PWD", pwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return SandboxProbeResult::Safe,
    };

    let started = Instant::now();
    let timeout = Duration::from_secs(6);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err_txt = String::new();
                if let Some(mut se) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut se, &mut err_txt);
                }
                let code = status.code().unwrap_or(-1);
                return match code {
                    0 => SandboxProbeResult::Safe,
                    2 => SandboxProbeResult::PasswordRequired,
                    3 => SandboxProbeResult::OpenError(err_txt.trim().to_string()),
                    other => {
                        let msg = format!(
                            "Isolated sandbox caught a native PDFium crash (code 0x{:08X}) while inspecting '{}'. Your other open tabs were kept safe.",
                            other as u32,
                            path.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
                        );
                        log_error(&msg);
                        SandboxProbeResult::Crashed(msg)
                    }
                };
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let msg = format!(
                        "Sandbox probe timed out after 6s on '{}' (possible infinite PDF stream loop).",
                        path.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
                    );
                    log_warn(&msg);
                    return SandboxProbeResult::Crashed(msg);
                }
                std::thread::sleep(Duration::from_millis(18));
            }
            Err(_) => return SandboxProbeResult::Safe,
        }
    }
}

// =========================================================================
// 2. SINGLE-INSTANCE WINDOWS NAMED PIPE IPC (#6)
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcOpenRequest {
    pub paths: Vec<PathBuf>,
    pub page: Option<usize>,
}

/// Attempts to forward startup PDF paths to an already-running instance over a Named Pipe.
/// Returns `true` if forwarded (meaning this secondary process should exit immediately).
#[cfg(windows)]
pub fn try_forward_to_existing_instance(paths: &[PathBuf], page: Option<usize>) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, WriteFile, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    let wide: Vec<u16> = IPC_PIPE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return false;
        }
        let req = IpcOpenRequest {
            paths: paths.to_vec(),
            page,
        };
        if let Ok(payload) = serde_json::to_vec(&req) {
            let mut written: u32 = 0;
            let _ = WriteFile(
                h,
                payload.as_ptr(),
                payload.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            );
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        CloseHandle(h);
        true
    }
}

#[cfg(not(windows))]
pub fn try_forward_to_existing_instance(_paths: &[PathBuf], _page: Option<usize>) -> bool {
    false
}

/// Spawns the background Named Pipe server thread so selecting 5–10 PDFs in Windows Explorer
/// queues all of them cleanly into the single active Rust PDF Reader window (#6).
#[cfg(windows)]
pub fn start_ipc_server(repaint_ctx: egui::Context) -> Receiver<IpcOpenRequest> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_INBOUND};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let (tx, rx) = mpsc::channel::<IpcOpenRequest>();
    std::thread::spawn(move || {
        let wide: Vec<u16> = IPC_PIPE_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        loop {
            unsafe {
                let pipe = CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_INBOUND,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    0,
                    65536,
                    0,
                    std::ptr::null(),
                );
                if pipe == INVALID_HANDLE_VALUE || pipe.is_null() {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                let connected = ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                    || GetLastError() == ERROR_PIPE_CONNECTED;
                if connected {
                    let mut all = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let mut read_n: u32 = 0;
                        let ok = ReadFile(
                            pipe,
                            chunk.as_mut_ptr(),
                            chunk.len() as u32,
                            &mut read_n,
                            std::ptr::null_mut(),
                        );
                        if ok == 0 || read_n == 0 {
                            break;
                        }
                        all.extend_from_slice(&chunk[..read_n as usize]);
                        if all.len() > 512_000 {
                            break;
                        }
                    }
                    if let Ok(req) = serde_json::from_slice::<IpcOpenRequest>(&all) {
                        let _ = tx.send(req);
                        repaint_ctx.request_repaint();
                    }
                    DisconnectNamedPipe(pipe);
                }
                CloseHandle(pipe);
            }
        }
    });
    rx
}

#[cfg(not(windows))]
pub fn start_ipc_server(_repaint_ctx: egui::Context) -> Receiver<IpcOpenRequest> {
    let (_tx, rx) = mpsc::channel();
    rx
}

#[cfg(windows)]
pub fn bring_window_to_front(hwnd_raw: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as *mut core::ffi::c_void;
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

#[cfg(not(windows))]
pub fn bring_window_to_front(_hwnd_raw: isize) {}

// =========================================================================
// 3. BATTERY SAVER / POWER STATUS (#10) & WINDOWS ANIMATION / ACCENT (#20, #23)
// =========================================================================

#[derive(Debug, Clone, Copy, Default)]
pub struct PowerStatus {
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_pct: Option<u8>,
}

impl PowerStatus {
    #[cfg(windows)]
    pub fn query() -> Self {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        unsafe {
            let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
            if GetSystemPowerStatus(&mut st) != 0 {
                let on_battery = st.ACLineStatus == 0;
                let battery_saver = (st.SystemStatusFlag & 1) != 0;
                let battery_pct = if st.BatteryLifePercent <= 100 {
                    Some(st.BatteryLifePercent)
                } else {
                    None
                };
                return Self {
                    on_battery,
                    battery_saver,
                    battery_pct,
                };
            }
        }
        Self::default()
    }

    #[cfg(not(windows))]
    pub fn query() -> Self {
        Self::default()
    }

    pub fn summary(&self) -> String {
        if self.battery_saver {
            format!(
                "Battery Saver ON ({}%)",
                self.battery_pct.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
            )
        } else if self.on_battery {
            format!(
                "On Battery ({}%)",
                self.battery_pct.map(|p| p.to_string()).unwrap_or_else(|| "?".into())
            )
        } else {
            "Plugged In (AC)".into()
        }
    }
}

/// Respects Windows accessibility setting: Settings -> Accessibility -> Visual effects -> Animation effects (#23).
#[cfg(windows)]
pub fn windows_animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled: i32 = 1;
    unsafe {
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut enabled as *mut i32 as *mut core::ffi::c_void,
            0,
        ) != 0
        {
            return enabled != 0;
        }
    }
    true
}

#[cfg(not(windows))]
pub fn windows_animations_enabled() -> bool {
    true
}

/// Reads the live Windows 11 System Accent Color from Registry (`DWM\ColorizationColor` / `AccentColor`) (#20).
#[cfg(windows)]
pub fn detect_windows_accent_color() -> Option<egui::Color32> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\DWM\0"
        .encode_utf16()
        .collect();
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        // Try AccentColor (ABGR) first, then ColorizationColor (ARGB)
        let mut found: Option<egui::Color32> = None;
        let accent_name: Vec<u16> = "AccentColor\0".encode_utf16().collect();
        let mut val: u32 = 0;
        let mut vtype: u32 = 0;
        let mut vsize: u32 = 4;
        if RegQueryValueExW(
            hkey,
            accent_name.as_ptr(),
            std::ptr::null(),
            &mut vtype,
            &mut val as *mut u32 as *mut u8,
            &mut vsize,
        ) == 0
            && vtype == REG_DWORD
        {
            let r = (val & 0xFF) as u8;
            let g = ((val >> 8) & 0xFF) as u8;
            let b = ((val >> 16) & 0xFF) as u8;
            found = Some(egui::Color32::from_rgb(r, g, b));
        } else {
            let col_name: Vec<u16> = "ColorizationColor\0".encode_utf16().collect();
            vsize = 4;
            if RegQueryValueExW(
                hkey,
                col_name.as_ptr(),
                std::ptr::null(),
                &mut vtype,
                &mut val as *mut u32 as *mut u8,
                &mut vsize,
            ) == 0
                && vtype == REG_DWORD
            {
                let r = ((val >> 16) & 0xFF) as u8;
                let g = ((val >> 8) & 0xFF) as u8;
                let b = (val & 0xFF) as u8;
                found = Some(egui::Color32::from_rgb(r, g, b));
            }
        }
        RegCloseKey(hkey);
        found
    }
}

#[cfg(not(windows))]
pub fn detect_windows_accent_color() -> Option<egui::Color32> {
    None
}

/// Safe rolling backup before overwriting an existing PDF (`%LOCALAPPDATA%\PdfReaderRust\backups`) (#4).
pub fn create_rolling_pdf_backup(source_path: &Path) -> Option<PathBuf> {
    if !source_path.exists() {
        return None;
    }
    let bdir = backups_dir();
    let _ = fs::create_dir_all(&bdir);
    let stem = source_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "doc".into());
    let safe_stem: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();
    let dest = bdir.join(format!("{safe_stem}_{}.bak.pdf", epoch_secs()));
    if fs::copy(source_path, &dest).is_ok() {
        prune_old_files(&bdir, "", ".bak.pdf", 8);
        Some(dest)
    } else {
        None
    }
}

/// Replaces `dest_path` with `tmp_path` using exponential retry for OneDrive / antivirus file locks (#4).
pub fn atomic_replace_with_retry(tmp_path: &Path, dest_path: &Path) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..5u32 {
        match fs::rename(tmp_path, dest_path) {
            Ok(()) => return Ok(()),
            Err(e1) => {
                // On Windows, rename fails when destination already exists or is briefly locked
                if dest_path.exists() {
                    if fs::copy(tmp_path, dest_path).is_ok() {
                        let _ = fs::remove_file(tmp_path);
                        return Ok(());
                    }
                }
                last_err = e1.to_string();
                let delay_ms = 60u64 * (1u64 << attempt);
                std::thread::sleep(Duration::from_millis(delay_ms));
            }
        }
    }
    Err(format!(
        "File is locked by another program (e.g., OneDrive or antivirus) after retries: {last_err}"
    ))
}

/// Formats a complete Diagnostics & Health Check report for Settings & bug reporting (#7).
#[allow(clippy::too_many_arguments)]
pub fn format_diagnostics_report(
    gpu_info: &str,
    vram_used_bytes: usize,
    vram_budget_bytes: usize,
    hw_summary: &str,
    power: PowerStatus,
    ocr_cache_files: usize,
    ocr_cache_bytes: u64,
    ocr_languages: &[String],
    pen_seen: bool,
    open_tabs: usize,
) -> String {
    let mut out = String::new();
    out.push_str("Rust Pdf v3.0.0 — System & Health Diagnostics\n");
    out.push_str("====================================================\n");
    out.push_str(&format!("GPU Backend   : {gpu_info}\n"));
    out.push_str(&format!(
        "VRAM Budget   : {:.1} MB / {:.1} MB\n",
        vram_used_bytes as f64 / (1024.0 * 1024.0),
        vram_budget_bytes as f64 / (1024.0 * 1024.0)
    ));
    out.push_str(&format!("System Memory : {hw_summary}\n"));
    out.push_str(&format!("Power State   : {}\n", power.summary()));
    out.push_str(&format!("Open Tabs     : {open_tabs}\n"));
    out.push_str(&format!(
        "OCR Packs     : {}\n",
        if ocr_languages.is_empty() {
            "None detected".into()
        } else {
            ocr_languages.join(", ")
        }
    ));
    out.push_str(&format!(
        "OCR Disk Cache: {} pages ({:.2} MB / 50.0 MB cap)\n",
        ocr_cache_files,
        ocr_cache_bytes as f64 / (1024.0 * 1024.0)
    ));
    out.push_str(&format!(
        "XP-Pen Stylus : {}\n",
        if pen_seen {
            "Active Windows Ink digitizer detected"
        } else {
            "Waiting for stylus input (WM_POINTER ready)"
        }
    ));
    out.push_str(&format!("Logs Dir      : {}\n", logs_dir().display()));
    out.push_str("\nRecent Event Log:\n");
    for line in recent_log_lines().iter().rev().take(25).rev() {
        out.push_str(line);
        out.push('\n');
    }
    out
}
