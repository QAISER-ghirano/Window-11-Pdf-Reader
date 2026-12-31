#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod features;
mod gpu_shader;
mod library;
mod models;
mod ocr_cache;
mod pdf_engine;
mod pdf_worker;
mod ui_extras;
mod ui_home;
mod ui_reader;
mod ui_sidebar;
mod undo;
mod win11_style;
mod win_clipboard;
mod win_ocr_tts;
mod win_pen;
mod win_stability;
mod win_system;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use egui::{
    Align2, Area, Color32, CornerRadius, Id, Key, Margin, Order, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, Vec2,
};
use lru::LruCache;

use crate::features::{
    clean_lookup_word, draw_define_popover, draw_signature_pad_window, launch_downloaded_installer,
    DefinePopoverState, DefineWorker, SignatureAction, SignaturePadState, UpdateStatus,
    UpdateWorker,
};
use crate::gpu_shader::{
    build_wgpu_configuration, paint_gpu_pdf_rect, sample_ambient_cover_hue, GpuHlKey, GpuTexKey,
    PdfGpuRenderer, SharedGpuRenderer,
};
use crate::library::{
    file_fingerprint, LibraryStore, RecoverySnapshot, SessionState, SessionTabState,
};
use crate::models::{
    meaningful_char_count, merge_native_and_ocr_chars, native_text_vertical_coverage, Annotation,
    AnnotationKind, AppPrefs, AppTheme, BookmarkEntry, CharBox, ContextAction, ContextMenuConfig,
    DigitalSignatureSummary, DragHandle, FormFieldInfo, HighlighterMode, LinkDest, MicaBackdrop,
    PageLink, PalettePreset, PdfPt, PdfRect, Rgba, SearchOptions, SpringValue, TextFontFamily,
    ThemeMode, Tool, ZoomFitMode,
};
use crate::ocr_cache::OcrDiskCache;
use crate::pdf_engine::{
    write_welcome_guide_pdf, MultiplyHighlight, PageOrganizerOp, PageTintMode, PdfSecurityInfo,
    SearchHit,
};
use crate::pdf_worker::{PageRenderKey, PdfWorker, TileRenderKey, WorkerCmd, WorkerReply};
use crate::ui_extras::{
    draw_command_palette, draw_diagnostics_window, draw_reading_ruler_overlay,
    draw_shortcuts_editor_window, draw_study_timer_inline, draw_thumbnail_scrubber_scrollbar,
    draw_update_banner, format_notes_markdown, CommandPaletteState, DiagnosticsAction,
    PaletteAction, StudyTimer, ToolSwitchToast, UpdateBannerAction,
};
use crate::ui_home::{draw_home_ui, HomeAction, HomeUiState};
use crate::ui_reader::{
    draw_color_swatch_grid, draw_context_menu, draw_expanded_sticky_notes,
    draw_floating_annotation_bar, draw_floating_zoom_bar, draw_inline_freetext_editor,
    draw_page_form_fields, draw_radial_quick_wheel, draw_text_selection_pill, handle_page_pointer,
    paint_page_annotations, ActiveDrag, ContextMenuState, LongPressTracker, RadialWheelState,
    ReaderEvent, TextSelection,
};
use crate::ui_sidebar::{draw_sidebar_panel, SidebarAction, SidebarTab, TocEditorState};
use crate::undo::UndoStack;
use crate::win11_style::{
    apply_win11_dwm_chrome, apply_windows11_theme_with_palette, commandbar_divider, extract_hwnd,
    fluent_acrylic_frame, handle_borderless_window_resize, icon_text, icons,
    install_windows11_fonts, load_app_logo_texture, paint_book_spine_gutter,
    paint_page_elevation_shadow, toolbar_chevron_btn, toolbar_icon_btn, FluentPalette,
};
use crate::win_clipboard::{copy_text_to_clipboard, read_clipboard_image};
use crate::win_ocr_tts::{
    build_speech_segments, list_available_ocr_languages, OcrRequest, OcrWorker, ReadAloudEngine,
    SpeechSegment, TtsEvent,
};
use crate::win_pen::{
    install_windows_pen_hook, pen_snapshot, set_windows_app_user_model_id, take_ctrl_c_pressed,
    take_ctrl_v_pressed,
};
use crate::win_stability::{
    bring_window_to_front, detect_windows_accent_color, init_stability_and_logging, log_info,
    logs_dir, run_sandbox_probe_child, start_ipc_server, try_forward_to_existing_instance,
    windows_animations_enabled, IpcOpenRequest, PowerStatus,
};
use crate::win_system::{
    detect_windows_light_theme, open_external_url, reveal_in_explorer, show_native_print_dialog,
    spawn_new_window, HardwareCacheProfile,
};

struct TabDoc {
    tab_id: u64,
    path: PathBuf,
    file_hash: String,
    title: String,
    page_sizes: Vec<(f32, f32)>,
    security: PdfSecurityInfo,
    signatures: Vec<DigitalSignatureSummary>,
    file_fingerprint: (u64, u64),
    last_disk_check: Instant,
    external_change_detected: bool,
    saved_cover: bool,
    ambient_cover_hue: Option<[u8; 3]>,
    current_page: usize,
    page_jump_draft: String,
    scroll_to_page: Option<usize>,
    scroll_offset: Vec2,
    pending_scroll_offset: Option<Vec2>,
    zoom_percent: u32,
    zoom_spring: SpringValue,
    fit_mode: ZoomFitMode,
    rotation_deg: u16,
    annotations: Vec<Annotation>,
    annot_rev: u64,
    bookmarks: Vec<BookmarkEntry>,
    undo: UndoStack,
    selected_annot_id: Option<u64>,
    editing_freetext_id: Option<u64>,
    freetext_just_created: bool,
    next_annot_id: u64,
    next_bookmark_id: u64,
    dirty: bool,
    saving: bool,
    page_textures: LruCache<PageRenderKey, TextureHandle>,
    fallback_textures: HashMap<usize, TextureHandle>,
    in_flight_renders: HashSet<PageRenderKey>,
    in_flight_tiles: HashSet<TileRenderKey>,
    in_flight_hl_masks: HashSet<(usize, u64)>,
    thumb_textures: HashMap<usize, TextureHandle>,
    in_flight_thumbs: HashSet<usize>,
    page_chars: HashMap<usize, Vec<CharBox>>,
    in_flight_chars: HashSet<usize>,
    ocr_in_flight: HashSet<usize>,
    ocr_completed: HashSet<usize>,
    page_links: HashMap<usize, Vec<PageLink>>,
    in_flight_links: HashSet<usize>,
    page_forms: HashMap<usize, Vec<FormFieldInfo>>,
    in_flight_forms: HashSet<usize>,
    page_crops: HashMap<usize, [f32; 4]>,
    nav_back: Vec<usize>,
    nav_forward: Vec<usize>,
    pending_recovery: Option<RecoverySnapshot>,
    last_recovery_save: Instant,
    text_selection: Option<TextSelection>,
    image_textures: HashMap<u64, TextureHandle>,
    search_query: String,
    search_hits: Vec<SearchHit>,
    search_cursor: usize,
    search_gen: u64,
    search_running: bool,
}

impl TabDoc {
    fn jump_to_page(&mut self, target: usize, record_history: bool) {
        let clamped = target.min(self.page_sizes.len().saturating_sub(1));
        if record_history && clamped != self.current_page {
            if self.nav_back.last().copied() != Some(self.current_page) {
                self.nav_back.push(self.current_page);
                if self.nav_back.len() > 64 {
                    self.nav_back.remove(0);
                }
            }
            self.nav_forward.clear();
        }
        self.current_page = clamped;
        self.page_jump_draft = (clamped + 1).to_string();
        self.scroll_to_page = Some(clamped);
    }

    fn navigate_back(&mut self) -> bool {
        if let Some(prev) = self.nav_back.pop() {
            self.nav_forward.push(self.current_page);
            self.jump_to_page(prev, false);
            true
        } else {
            false
        }
    }

    fn navigate_forward(&mut self) -> bool {
        if let Some(next) = self.nav_forward.pop() {
            self.nav_back.push(self.current_page);
            self.jump_to_page(next, false);
            true
        } else {
            false
        }
    }
}

struct PasswordPrompt {
    tab_id: u64,
    path: PathBuf,
    draft: String,
    error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarFlyout {
    Zoom,
    Highlight,
    Underline,
    Pen,
    Shapes,
    Text,
    Theme,
    More,
}

#[derive(Default)]
struct ReadAloudState {
    active: bool,
    playing: bool,
    paused: bool,
    tab_id: u64,
    rate: i32,
    segments: Vec<SpeechSegment>,
    cursor: usize,
    seq_id: u64,
    waiting_for_ocr: Option<(u64, usize)>,
}

struct PendingOpenMeta {
    page_override: Option<usize>,
    zoom_override: Option<u32>,
    fit_override: Option<ZoomFitMode>,
    rotation_override: Option<u16>,
    make_active: bool,
}

struct PdfReaderApp {
    hwnd: isize,
    app_logo: TextureHandle,
    hw_profile: HardwareCacheProfile,
    gpu_renderer: Option<SharedGpuRenderer>,
    worker: PdfWorker,
    ocr_worker: OcrWorker,
    ocr_disk_cache: OcrDiskCache,
    read_aloud: ReadAloudEngine,
    read_aloud_state: ReadAloudState,
    define_worker: DefineWorker,
    define_popover: DefinePopoverState,
    update_worker: UpdateWorker,
    update_status: UpdateStatus,
    ipc_rx: Receiver<IpcOpenRequest>,
    worker_ready: bool,
    library: LibraryStore,
    prefs: AppPrefs,
    context_config: ContextMenuConfig,
    on_home: bool,
    fullscreen: bool,
    zen_mode: bool,
    sidebar_tab: SidebarTab,
    toc_editor: TocEditorState,
    home_ui: HomeUiState,
    radial_wheel: RadialWheelState,
    study_timer: StudyTimer,
    command_palette: CommandPaletteState,
    signature_pad: SignaturePadState,
    sig_thumbs: HashMap<String, TextureHandle>,
    tool_toast: ToolSwitchToast,
    shortcuts_editor_open: bool,
    diagnostics_open: bool,
    active_tool: Tool,
    last_shape_tool: Tool,
    palette_open: bool,
    floating_bar_offset: Vec2,
    open_flyout: Option<(ToolbarFlyout, Pos2)>,
    write_text_color: Rgba,
    write_text_size: f32,
    active_drag: ActiveDrag,
    long_press: LongPressTracker,
    ctx_menu: ContextMenuState,
    search_open: bool,
    search_all_tabs: bool,
    search_options: SearchOptions,
    home_search: String,
    tabs: Vec<TabDoc>,
    active_tab: usize,
    split_tab: Option<usize>,
    next_tab_id: u64,
    pending_opens: HashMap<u64, PendingOpenMeta>,
    password_prompt: Option<PasswordPrompt>,
    disk_conflict_modal: Option<(u64, PathBuf)>,
    active_op_progress: Option<(String, f32)>,
    cover_textures: HashMap<String, TextureHandle>,
    status_msg: String,
    pinch_active: bool,
    reading_ruler_y: f32,
    power_status: PowerStatus,
    last_power_check: Instant,
    system_accent: Option<Color32>,
    os_animations: bool,
    ocr_langs: Vec<String>,
    last_theme_check: Instant,
    last_session_save: Instant,
    restore_active_idx: Option<usize>,
    restore_split_idx: Option<usize>,
    restore_on_home: Option<bool>,
}

impl PdfReaderApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        startup_pdfs: Vec<PathBuf>,
        startup_page: Option<usize>,
    ) -> Self {
        let hwnd = extract_hwnd(cc);
        let hw_profile = HardwareCacheProfile::detect();
        let library = LibraryStore::open_default();
        let mut prefs = library.load_prefs();
        let context_config = library.load_context_menu();
        let system_accent = detect_windows_accent_color();
        let os_animations = windows_animations_enabled();
        let power_status = PowerStatus::query();
        let ocr_langs = list_available_ocr_languages();

        // Initialize native DirectX 12 / DX11 wgpu GPU shader renderer (#2, #3, #8)!
        let gpu_renderer = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| PdfGpuRenderer::init(rs, hw_profile.vram_budget_bytes));

        // Sync initial theme cleanly (honoring ThemeMode::Auto against Windows 11!)
        let resolved = prefs.theme_mode.resolve(detect_windows_light_theme());
        prefs.theme = resolved;
        prefs.invert_pages_in_dark = resolved == AppTheme::Dark;

        install_windows11_fonts(&cc.egui_ctx);
        let init_palette = FluentPalette::for_theme_and_preset(
            prefs.theme,
            prefs.palette_preset,
            system_accent,
            None,
        );
        apply_windows11_theme_with_palette(&cc.egui_ctx, prefs.theme, &init_palette, prefs.touch_mode);
        apply_win11_dwm_chrome(hwnd, prefs.theme, prefs.mica_backdrop);
        install_windows_pen_hook(hwnd);
        let app_logo = load_app_logo_texture(&cc.egui_ctx);

        let worker = PdfWorker::spawn(cc.egui_ctx.clone());
        let ocr_worker = OcrWorker::spawn(cc.egui_ctx.clone());
        let ocr_disk_cache = OcrDiskCache::open_default();
        let read_aloud = ReadAloudEngine::spawn(cc.egui_ctx.clone());
        let define_worker = DefineWorker::spawn(cc.egui_ctx.clone());
        let update_worker = UpdateWorker::spawn(cc.egui_ctx.clone());
        let ipc_rx = start_ipc_server(cc.egui_ctx.clone());

        if prefs.auto_check_updates {
            update_worker.check_now();
        }

        let gpu_tag = gpu_renderer
            .as_ref()
            .and_then(|g| g.lock().ok().map(|s| s.adapter_summary().to_string()))
            .unwrap_or_else(|| "CPU fallback".into());

        let mut app = Self {
            hwnd,
            app_logo,
            hw_profile,
            gpu_renderer,
            worker,
            ocr_worker,
            ocr_disk_cache,
            read_aloud,
            read_aloud_state: ReadAloudState::default(),
            define_worker,
            define_popover: DefinePopoverState::default(),
            update_worker,
            update_status: UpdateStatus::Idle,
            ipc_rx,
            worker_ready: false,
            library,
            prefs,
            context_config,
            on_home: true,
            fullscreen: false,
            zen_mode: false,
            sidebar_tab: SidebarTab::Contents,
            toc_editor: TocEditorState::default(),
            home_ui: HomeUiState::default(),
            radial_wheel: RadialWheelState::default(),
            study_timer: StudyTimer::default(),
            command_palette: CommandPaletteState::default(),
            signature_pad: SignaturePadState::default(),
            sig_thumbs: HashMap::new(),
            tool_toast: ToolSwitchToast::default(),
            shortcuts_editor_open: false,
            diagnostics_open: false,
            active_tool: Tool::Select,
            last_shape_tool: Tool::Rectangle,
            palette_open: false,
            floating_bar_offset: Vec2::ZERO,
            open_flyout: None,
            write_text_color: Rgba::BLACK_PEN,
            write_text_size: 16.0,
            active_drag: ActiveDrag::None,
            long_press: LongPressTracker::default(),
            ctx_menu: ContextMenuState::default(),
            search_open: false,
            search_all_tabs: false,
            search_options: SearchOptions::default(),
            home_search: String::new(),
            tabs: Vec::new(),
            active_tab: 0,
            split_tab: None,
            next_tab_id: 1,
            pending_opens: HashMap::new(),
            password_prompt: None,
            disk_conflict_modal: None,
            active_op_progress: None,
            cover_textures: HashMap::new(),
            status_msg: format!("Ready · {gpu_tag}"),
            pinch_active: false,
            reading_ruler_y: 260.0,
            power_status,
            last_power_check: Instant::now(),
            system_accent,
            os_animations,
            ocr_langs,
            last_theme_check: Instant::now(),
            last_session_save: Instant::now(),
            restore_active_idx: None,
            restore_split_idx: None,
            restore_on_home: None,
        };

        if !startup_pdfs.is_empty() {
            for (idx, path) in startup_pdfs.into_iter().enumerate() {
                app.request_open_pdf_with_meta(
                    &path,
                    None,
                    PendingOpenMeta {
                        page_override: if idx == 0 { startup_page } else { None },
                        zoom_override: None,
                        fit_override: None,
                        rotation_override: None,
                        make_active: idx == 0,
                    },
                );
            }
        } else {
            // Instant Session Restore: reopen last tabs cleanly if they still exist on disk!
            let sess = app.library.load_session();
            let valid_tabs: Vec<SessionTabState> = sess
                .tabs
                .into_iter()
                .filter(|t| Path::new(&t.path).exists())
                .take(8)
                .collect();
            if !valid_tabs.is_empty() {
                app.restore_active_idx = Some(sess.active_tab.min(valid_tabs.len() - 1));
                app.restore_split_idx = sess.split_tab;
                app.restore_on_home = Some(sess.on_home);
                for st in valid_tabs {
                    app.request_open_pdf_with_meta(
                        Path::new(&st.path),
                        None,
                        PendingOpenMeta {
                            page_override: Some(st.page),
                            zoom_override: Some(st.zoom_percent),
                            fit_override: Some(st.fit_mode),
                            rotation_override: Some(st.rotation),
                            make_active: !sess.on_home,
                        },
                    );
                }
            }
        }

        app
    }

    fn current_palette(&self) -> FluentPalette {
        let ambient = if self.prefs.ambient_cover_tint && !self.on_home {
            self.tabs.get(self.active_tab).and_then(|t| t.ambient_cover_hue)
        } else {
            None
        };
        FluentPalette::for_theme_and_preset(
            self.prefs.theme,
            self.prefs.palette_preset,
            self.system_accent,
            ambient,
        )
    }

    fn apply_theme_and_chrome(&mut self, ctx: &egui::Context) {
        let pal = self.current_palette();
        apply_windows11_theme_with_palette(ctx, self.prefs.theme, &pal, self.prefs.touch_mode);
        apply_win11_dwm_chrome(self.hwnd, self.prefs.theme, self.prefs.mica_backdrop);
    }

    fn set_tool_with_toast(&mut self, tool: Tool, shortcut_badge: Option<u8>) {
        self.active_tool = tool;
        let dot = match tool {
            Tool::Highlight1 => self.prefs.hl1.color.opaque(),
            Tool::Highlight2 => self.prefs.hl2.color.opaque(),
            Tool::Underline1 => self.prefs.ul1.color.opaque(),
            Tool::Pen1 => self.prefs.pen1.color.opaque(),
            Tool::Pen2 => self.prefs.pen2.color.opaque(),
            Tool::Eraser | Tool::Redact => Rgba::RED_INK.opaque(),
            Tool::Rectangle | Tool::Ellipse | Tool::Arrow | Tool::Callout => {
                self.prefs.shape_color.opaque()
            }
            Tool::StickyNote => Rgba::ORANGE_NOTE.opaque(),
            _ => self.current_palette().accent,
        };
        let txt = if let Some(d) = shortcut_badge {
            format!("[{d}] {}", tool.label())
        } else {
            tool.label().to_string()
        };
        self.tool_toast.show(txt, dot);
    }

    fn set_theme_mode(&mut self, ctx: &egui::Context, mode: ThemeMode) {
        self.prefs.theme_mode = mode;
        let resolved = mode.resolve(detect_windows_light_theme());
        self.prefs.theme = resolved;
        self.prefs.invert_pages_in_dark = resolved == AppTheme::Dark;
        self.apply_theme_and_chrome(ctx);
        self.library.save_prefs(&self.prefs);
    }

    fn set_palette_preset(&mut self, ctx: &egui::Context, preset: PalettePreset) {
        self.prefs.palette_preset = preset;
        if preset == PalettePreset::OledBlack || preset == PalettePreset::MidnightSlate {
            self.prefs.theme_mode = ThemeMode::Dark;
            self.prefs.theme = AppTheme::Dark;
            self.prefs.invert_pages_in_dark = true;
        } else if preset == PalettePreset::WarmPaper {
            self.prefs.theme_mode = ThemeMode::Sepia;
            self.prefs.theme = AppTheme::Sepia;
            self.prefs.invert_pages_in_dark = false;
        }
        self.apply_theme_and_chrome(ctx);
        self.library.save_prefs(&self.prefs);
        self.status_msg = format!("Palette: {}", preset.label());
    }

    fn set_mica_backdrop(&mut self, ctx: &egui::Context, mat: MicaBackdrop) {
        self.prefs.mica_backdrop = mat;
        self.apply_theme_and_chrome(ctx);
        self.library.save_prefs(&self.prefs);
        self.status_msg = format!("Window material: {}", mat.label());
    }

    fn cycle_theme_quick(&mut self, ctx: &egui::Context) {
        let next = match self.prefs.theme {
            AppTheme::Light => ThemeMode::Sepia,
            AppTheme::Sepia => ThemeMode::Dark,
            AppTheme::Dark => ThemeMode::Light,
        };
        self.set_theme_mode(ctx, next);
        self.status_msg = format!("Reading theme: {}", next.label());
    }

    fn poll_auto_system_theme(&mut self, ctx: &egui::Context) {
        if self.last_theme_check.elapsed() < Duration::from_secs(4) {
            return;
        }
        self.last_theme_check = Instant::now();
        let new_accent = detect_windows_accent_color();
        let accent_changed = new_accent != self.system_accent;
        if accent_changed {
            self.system_accent = new_accent;
        }
        let mut need_apply = accent_changed && self.prefs.palette_preset == PalettePreset::SystemAccent;
        if self.prefs.theme_mode == ThemeMode::Auto {
            let resolved = ThemeMode::Auto.resolve(detect_windows_light_theme());
            if resolved != self.prefs.theme {
                self.prefs.theme = resolved;
                self.prefs.invert_pages_in_dark = resolved == AppTheme::Dark;
                need_apply = true;
            }
        }
        if need_apply {
            self.apply_theme_and_chrome(ctx);
        }
    }

    fn poll_power_and_ipc(&mut self) {
        if self.last_power_check.elapsed() >= Duration::from_secs(10) {
            self.last_power_check = Instant::now();
            self.power_status = PowerStatus::query();
        }
        // Single-Instance Named Pipe IPC queue (#6): open all files selected in Windows Explorer!
        while let Ok(req) = self.ipc_rx.try_recv() {
            bring_window_to_front(self.hwnd);
            for (i, path) in req.paths.into_iter().enumerate() {
                if path.exists() {
                    self.request_open_pdf_with_meta(
                        &path,
                        None,
                        PendingOpenMeta {
                            page_override: if i == 0 { req.page } else { None },
                            zoom_override: None,
                            fit_override: None,
                            rotation_override: None,
                            make_active: i == 0,
                        },
                    );
                }
            }
        }
        // Drain Define / Translate replies (#17)
        for res in self.define_worker.drain_replies() {
            self.define_popover.loading = false;
            self.define_popover.result = Some(res);
        }
        // Drain Verified Auto-Updater replies (#18)
        for st in self.update_worker.drain() {
            if let UpdateStatus::Error(ref e) = st {
                self.status_msg = e.clone();
            } else if matches!(st, UpdateStatus::UpToDate) && matches!(self.update_status, UpdateStatus::Checking) {
                self.status_msg = "Rust Pdf v3.0.0 is up to date!".into();
            }
            self.update_status = st;
        }
    }

    fn toggle_touch_mode(&mut self, ctx: &egui::Context) {
        self.prefs.touch_mode = !self.prefs.touch_mode;
        self.apply_theme_and_chrome(ctx);
        self.library.save_prefs(&self.prefs);
        self.status_msg = if self.prefs.touch_mode {
            "Touchscreen Mode enabled — larger touch controls & handles".into()
        } else {
            "Desktop Mode enabled".into()
        };
    }

    fn active_tint_mode(&self) -> PageTintMode {
        match self.prefs.theme {
            AppTheme::Dark if self.prefs.invert_pages_in_dark => PageTintMode::DarkInverted,
            AppTheme::Sepia => PageTintMode::Sepia {
                warmth_pct: ((self.prefs.sepia_warmth * 100.0).round() as u8).clamp(15, 100),
            },
            _ => PageTintMode::Light,
        }
    }

    fn persist_session_now(&mut self) {
        self.last_session_save = Instant::now();
        let tabs: Vec<SessionTabState> = self
            .tabs
            .iter()
            .map(|t| SessionTabState {
                path: t.path.to_string_lossy().to_string(),
                page: t.current_page,
                zoom_percent: t.zoom_percent,
                fit_mode: t.fit_mode,
                rotation: t.rotation_deg,
            })
            .collect();
        let sess = SessionState {
            tabs,
            active_tab: self.active_tab,
            on_home: self.on_home,
            split_tab: self.split_tab,
        };
        self.library.save_session(&sess);
    }

    fn poll_recovery_and_session(&mut self) {
        // Auto-save crash-recovery snapshot every 4 seconds for any dirty tab (#18)
        for tab in &mut self.tabs {
            if tab.dirty && tab.last_recovery_save.elapsed() >= Duration::from_secs(4) {
                tab.last_recovery_save = Instant::now();
                self.library
                    .save_recovery_snapshot(&tab.path.to_string_lossy(), &tab.annotations);
            }
        }
        if self.last_session_save.elapsed() >= Duration::from_secs(6) {
            self.persist_session_now();
        }
    }

    fn open_pdf_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open PDF Document")
            .add_filter("PDF Documents", &["pdf"])
            .pick_file()
        {
            self.request_open_pdf(&path, None);
        }
    }

    fn open_welcome_guide(&mut self) {
        let welcome_path = self.library.welcome_pdf_path();
        if !welcome_path.exists() {
            if let Err(e) = write_welcome_guide_pdf(&welcome_path) {
                self.status_msg = e;
                return;
            }
        }
        self.request_open_pdf(&welcome_path, None);
    }

    fn request_open_pdf(&mut self, path: &Path, password: Option<String>) {
        self.request_open_pdf_with_meta(
            path,
            password,
            PendingOpenMeta {
                page_override: None,
                zoom_override: None,
                fit_override: None,
                rotation_override: None,
                make_active: true,
            },
        );
    }

    fn request_open_pdf_with_meta(
        &mut self,
        path: &Path,
        password: Option<String>,
        meta: PendingOpenMeta,
    ) {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let norm = canonical.to_string_lossy().to_lowercase();

        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.path.to_string_lossy().to_lowercase() == norm)
        {
            if meta.make_active {
                self.active_tab = idx;
                self.on_home = false;
                if let Some(pg) = meta.page_override {
                    self.tabs[idx].jump_to_page(pg, true);
                }
            }
            self.status_msg = format!("Switched to open tab: {}", self.tabs[idx].title);
            return;
        }

        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        self.pending_opens.insert(tab_id, meta);
        self.status_msg = format!(
            "Opening '{}'...",
            canonical.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
        );
        let is_welcome = canonical == self.library.welcome_pdf_path();
        self.worker.send(WorkerCmd::OpenDoc {
            tab_id,
            path: canonical,
            password,
            skip_sandbox: is_welcome,
        });
    }

    fn trigger_manual_ocr_current_page(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        let pg = tab.current_page;
        tab.ocr_completed.remove(&pg);
        tab.ocr_in_flight.insert(pg);
        self.worker.send(WorkerCmd::RenderForOcr {
            tab_id: tab.tab_id,
            page_index: pg,
            rotation: tab.rotation_deg,
        });
        self.status_msg = format!("Running enhanced Windows 11 OCR on page {}...", pg + 1);
    }

    fn add_quick_bookmark_current_page(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        let pg = tab.current_page;
        let id = tab.next_bookmark_id;
        tab.next_bookmark_id += 1;
        tab.undo.record("Bookmark Page", &tab.annotations, &tab.bookmarks);
        tab.bookmarks.push(BookmarkEntry {
            id,
            parent_id: None,
            title: format!("Bookmark — Page {}", pg + 1),
            page_index: pg,
            depth: 0,
            color: Some(Rgba::TEAL_INK),
        });
        self.library
            .save_custom_toc(&tab.path.to_string_lossy(), &tab.bookmarks);
        self.status_msg = format!("Bookmarked page {} (saved in Contents)", pg + 1);
    }

    fn print_active_tab(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let page_count = tab.page_sizes.len();
        let cur_page = tab.current_page;
        match show_native_print_dialog(self.hwnd, page_count, cur_page) {
            Ok(Some(sel)) => {
                let mut highlights_by_page: HashMap<usize, Vec<MultiplyHighlight>> = HashMap::new();
                let mut hidden_by_page: HashMap<usize, Vec<usize>> = HashMap::new();
                for a in &tab.annotations {
                    if a.is_deleted {
                        if let Some(ni) = a.native_annot_index {
                            hidden_by_page.entry(a.page_index).or_default().push(ni);
                        }
                        continue;
                    }
                    match &a.kind {
                        AnnotationKind::Highlight { quads, color, .. } => {
                            highlights_by_page.entry(a.page_index).or_default().push(MultiplyHighlight {
                                quads: quads.clone(),
                                freehand_points: Vec::new(),
                                freehand_width: 0.0,
                                color: *color,
                            });
                        }
                        AnnotationKind::FreehandHighlight { points, color, width } => {
                            highlights_by_page.entry(a.page_index).or_default().push(MultiplyHighlight {
                                quads: Vec::new(),
                                freehand_points: points.clone(),
                                freehand_width: *width,
                                color: *color,
                            });
                        }
                        _ => {}
                    }
                }
                let n = sel.pages.len();
                self.worker.send(WorkerCmd::PrintPages {
                    tab_id: tab.tab_id,
                    doc_title: tab.title.clone(),
                    hdc_raw: sel.hdc_raw,
                    pages: sel.pages,
                    include_highlights: true,
                    highlights_by_page,
                    hidden_by_page,
                });
                self.status_msg = format!("Sending {n} page(s) to Windows printer...");
            }
            Ok(None) => {}
            Err(e) => self.status_msg = e,
        }
    }

    fn export_notes_markdown(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let default_name = format!("{} - Study Notes.md", tab.title);
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("Export Study Notes to Markdown")
            .set_file_name(&default_name)
            .add_filter("Markdown", &["md"])
            .save_file()
        {
            let md = format_notes_markdown(&tab.title, &tab.path, &tab.annotations);
            match std::fs::write(&dest, md.as_bytes()) {
                Ok(()) => self.status_msg = format!("Exported study notes to '{}'", dest.display()),
                Err(e) => self.status_msg = format!("Export failed: {e}"),
            }
        }
    }

    fn poll_worker_replies(&mut self, ctx: &egui::Context) {
        for reply in self.worker.drain_replies() {
            match reply {
                WorkerReply::Ready => {
                    self.worker_ready = true;
                }
                WorkerReply::InitError(e) => {
                    self.status_msg = format!("PDFium error: {e}");
                }
                WorkerReply::OpProgress { label, pct } => {
                    self.active_op_progress = Some((label, pct));
                }
                WorkerReply::OpClear => {
                    self.active_op_progress = None;
                }
                WorkerReply::OpNotice { message } => {
                    self.status_msg = message;
                }
                WorkerReply::PasswordRequired { tab_id, path } => {
                    self.pending_opens.remove(&tab_id);
                    let err = self
                        .password_prompt
                        .as_ref()
                        .filter(|pp| pp.path == path)
                        .map(|_| "Incorrect password. Please try again.".to_string());
                    self.password_prompt = Some(PasswordPrompt {
                        tab_id,
                        path,
                        draft: String::new(),
                        error: err,
                    });
                }
                WorkerReply::DocError { tab_id, message } => {
                    self.pending_opens.remove(&tab_id);
                    self.status_msg = message;
                }
                WorkerReply::DocOpened {
                    tab_id,
                    path,
                    info,
                } => {
                    let meta = self.pending_opens.remove(&tab_id);
                    self.password_prompt = None;

                    let path_str = path.to_string_lossy().to_string();
                    let title = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Untitled".into());

                    let bookmarks = self
                        .library
                        .load_custom_toc(&path_str)
                        .filter(|b| !b.is_empty())
                        .unwrap_or(info.bookmarks);

                    let next_annot_id = info.saved_annotations.iter().map(|a| a.id).max().unwrap_or(99) + 1;
                    let next_bookmark_id = bookmarks.iter().map(|b| b.id).max().unwrap_or(99) + 1;
                    let default_pg = self.library.last_page_for(&path_str);
                    let start_page = meta
                        .as_ref()
                        .and_then(|m| m.page_override)
                        .unwrap_or(default_pg)
                        .min(info.page_sizes.len().saturating_sub(1));

                    let page_total = info.page_sizes.len();
                    let file_bytes = info.security.file_bytes;
                    let fp = file_fingerprint(&path);
                    self.library.upsert_opened(&path, &title, page_total, file_bytes);
                    let id = LibraryStore::doc_id(&path_str);
                    let has_cover = self.library.cover_path(&id).exists();
                    let pending_recovery = self.library.load_recovery_snapshot(&path_str);

                    let lru_cap = NonZeroUsize::new(self.hw_profile.texture_lru_pages.max(12)).unwrap();
                    let make_active = meta.as_ref().map(|m| m.make_active).unwrap_or(true);
                    let init_zoom = meta.as_ref().and_then(|m| m.zoom_override).unwrap_or(100);
                    let file_hash = OcrDiskCache::file_fingerprint_hash(&path);

                    let tab = TabDoc {
                        tab_id,
                        path,
                        file_hash,
                        title: title.clone(),
                        page_sizes: info.page_sizes,
                        security: info.security,
                        signatures: info.signatures,
                        file_fingerprint: fp,
                        last_disk_check: Instant::now(),
                        external_change_detected: false,
                        saved_cover: has_cover,
                        ambient_cover_hue: None,
                        current_page: start_page,
                        page_jump_draft: (start_page + 1).to_string(),
                        scroll_to_page: if start_page > 0 { Some(start_page) } else { None },
                        scroll_offset: Vec2::ZERO,
                        pending_scroll_offset: None,
                        zoom_percent: init_zoom,
                        zoom_spring: SpringValue::new(init_zoom as f32),
                        fit_mode: meta
                            .as_ref()
                            .and_then(|m| m.fit_override)
                            .unwrap_or(ZoomFitMode::FitWidth),
                        rotation_deg: meta.as_ref().and_then(|m| m.rotation_override).unwrap_or(0),
                        annotations: info.saved_annotations,
                        annot_rev: 0,
                        bookmarks,
                        undo: UndoStack::new(64),
                        selected_annot_id: None,
                        editing_freetext_id: None,
                        freetext_just_created: false,
                        next_annot_id,
                        next_bookmark_id,
                        dirty: false,
                        saving: false,
                        page_textures: LruCache::new(lru_cap),
                        fallback_textures: HashMap::new(),
                        in_flight_renders: HashSet::new(),
                        in_flight_tiles: HashSet::new(),
                        in_flight_hl_masks: HashSet::new(),
                        thumb_textures: HashMap::new(),
                        in_flight_thumbs: HashSet::new(),
                        page_chars: HashMap::new(),
                        in_flight_chars: HashSet::new(),
                        ocr_in_flight: HashSet::new(),
                        ocr_completed: HashSet::new(),
                        page_links: HashMap::new(),
                        in_flight_links: HashSet::new(),
                        page_forms: HashMap::new(),
                        in_flight_forms: HashSet::new(),
                        page_crops: HashMap::new(),
                        nav_back: Vec::new(),
                        nav_forward: Vec::new(),
                        pending_recovery,
                        last_recovery_save: Instant::now(),
                        text_selection: None,
                        image_textures: HashMap::new(),
                        search_query: String::new(),
                        search_hits: Vec::new(),
                        search_cursor: 0,
                        search_gen: 0,
                        search_running: false,
                    };

                    self.tabs.push(tab);
                    if make_active {
                        self.active_tab = self.tabs.len() - 1;
                        self.on_home = false;
                    }
                    // Finalize restored active/split indices once all session tabs finish loading
                    if self.pending_opens.is_empty() {
                        if let Some(aidx) = self.restore_active_idx.take() {
                            if aidx < self.tabs.len() {
                                self.active_tab = aidx;
                            }
                        }
                        if let Some(sidx) = self.restore_split_idx.take() {
                            if sidx < self.tabs.len() && sidx != self.active_tab {
                                self.split_tab = Some(sidx);
                            }
                        }
                        if let Some(oh) = self.restore_on_home.take() {
                            self.on_home = oh;
                        }
                    }
                    self.status_msg = format!("Live file · {page_total} pages");
                    self.persist_session_now();
                }
                WorkerReply::DocReloaded {
                    tab_id,
                    info,
                    focus_page,
                    status_note,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        let page_total = info.page_sizes.len();
                        tab.page_sizes = info.page_sizes;
                        tab.security = info.security;
                        tab.signatures = info.signatures;
                        tab.file_hash = OcrDiskCache::file_fingerprint_hash(&tab.path);
                        let target_pg = focus_page
                            .unwrap_or(tab.current_page)
                            .min(page_total.saturating_sub(1));
                        tab.current_page = target_pg;
                        tab.page_jump_draft = (target_pg + 1).to_string();
                        if focus_page.is_some() {
                            tab.scroll_to_page = Some(target_pg);
                        }
                        tab.annotations = info.saved_annotations;
                        tab.next_annot_id = tab.annotations.iter().map(|a| a.id).max().unwrap_or(99) + 1;
                        tab.annot_rev += 1;
                        tab.page_textures.clear();
                        tab.fallback_textures.clear();
                        tab.in_flight_renders.clear();
                        tab.in_flight_tiles.clear();
                        tab.in_flight_hl_masks.clear();
                        tab.thumb_textures.clear();
                        tab.in_flight_thumbs.clear();
                        tab.page_chars.clear();
                        tab.in_flight_chars.clear();
                        tab.ocr_in_flight.clear();
                        tab.ocr_completed.clear();
                        tab.page_links.clear();
                        tab.in_flight_links.clear();
                        tab.page_forms.clear();
                        tab.in_flight_forms.clear();
                        tab.page_crops.clear();
                        if let Some(ref gpu) = self.gpu_renderer {
                            if let Ok(mut g) = gpu.lock() {
                                g.drop_tab(tab_id);
                            }
                        }
                        tab.text_selection = None;
                        tab.dirty = false;
                        tab.external_change_detected = false;
                        tab.file_fingerprint = file_fingerprint(&tab.path);
                        tab.last_disk_check = Instant::now();
                        self.library.upsert_opened(
                            &tab.path,
                            &tab.title,
                            page_total,
                            tab.security.file_bytes,
                        );
                        self.status_msg = status_note
                            .unwrap_or_else(|| format!("Reloaded live file from disk · {page_total} pages"));
                    }
                }
                WorkerReply::PageRendered {
                    tab_id,
                    key,
                    bitmap,
                    page_native_annots,
                    page_chars,
                    page_links,
                    page_forms,
                    content_crop,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.in_flight_renders.remove(&key);
                        if let Some(crop) = content_crop {
                            tab.page_crops.insert(key.page_index, crop);
                        }
                        if let Some(links) = page_links {
                            tab.in_flight_links.remove(&key.page_index);
                            tab.page_links.insert(key.page_index, links);
                        }
                        if let Some(forms) = page_forms {
                            tab.in_flight_forms.remove(&key.page_index);
                            tab.page_forms.insert(key.page_index, forms);
                        }
                        for (native_idx, subtype, rect) in page_native_annots {
                            let already = tab.annotations.iter().any(|a| {
                                a.page_index == key.page_index && a.native_annot_index == Some(native_idx)
                            });
                            if !already {
                                let id = tab.next_annot_id;
                                tab.next_annot_id += 1;
                                tab.annotations.push(Annotation {
                                    id,
                                    page_index: key.page_index,
                                    native_annot_index: Some(native_idx),
                                    is_new: false,
                                    is_modified: false,
                                    is_deleted: false,
                                    kind: AnnotationKind::SavedNative { subtype, rect },
                                });
                            }
                        }

                        // Smart OCR trigger + Battery Saver awareness (#10) + Persistent OCR Disk Cache (#11)!
                        if let Some(chars) = page_chars {
                            tab.in_flight_chars.remove(&key.page_index);
                            let meaningful = meaningful_char_count(&chars);
                            let ph = tab.page_sizes.get(key.page_index).map(|s| s.1).unwrap_or(792.0);
                            let needs_ocr = meaningful < 80
                                || (meaningful < 220 && native_text_vertical_coverage(&chars, ph) < 0.14);
                            let near_current = (key.page_index as isize - tab.current_page as isize).abs() <= 1;
                            if !needs_ocr || near_current {
                                tab.page_chars.insert(key.page_index, chars);
                            }
                            let ocr_paused = self.prefs.battery_saver_throttle && self.power_status.battery_saver;
                            if needs_ocr
                                && near_current
                                && !ocr_paused
                                && !tab.ocr_in_flight.contains(&key.page_index)
                                && !tab.ocr_completed.contains(&key.page_index)
                            {
                                // Instant hit from persistent tiny on-disk OCR cache (#11)!
                                if let Some(cached) = self.ocr_disk_cache.load(&tab.file_hash, key.page_index, key.rotation) {
                                    tab.ocr_completed.insert(key.page_index);
                                    let merged = match tab.page_chars.get(&key.page_index) {
                                        Some(existing) => merge_native_and_ocr_chars(existing, cached),
                                        None => cached,
                                    };
                                    tab.page_chars.insert(key.page_index, merged);
                                } else {
                                    tab.ocr_in_flight.insert(key.page_index);
                                    if bitmap.width >= 800 {
                                        if let Some(&(pw, ph)) = tab.page_sizes.get(key.page_index) {
                                            self.ocr_worker.enqueue(OcrRequest {
                                                tab_id,
                                                file_hash: tab.file_hash.clone(),
                                                page_index: key.page_index,
                                                page_w: pw,
                                                page_h: ph,
                                                rotation: key.rotation,
                                                bmp_w: bitmap.width as u32,
                                                bmp_h: bitmap.height as u32,
                                                rgba: bitmap.rgba.clone(),
                                            });
                                        }
                                    } else {
                                        self.worker.send(WorkerCmd::RenderForOcr {
                                            tab_id,
                                            page_index: key.page_index,
                                            rotation: key.rotation,
                                        });
                                    }
                                }
                            }
                        }

                        // Capture Page 1 cover thumbnail & dominant ambient hue (#25)
                        if key.page_index == 0 && key.tint_mode == PageTintMode::Light {
                            if tab.ambient_cover_hue.is_none() {
                                tab.ambient_cover_hue =
                                    sample_ambient_cover_hue(&bitmap.rgba, bitmap.width, bitmap.height);
                            }
                            if !tab.saved_cover {
                                let path_str = tab.path.to_string_lossy().to_string();
                                self.library.save_cover_from_rgba(
                                    &path_str,
                                    bitmap.width as u32,
                                    bitmap.height as u32,
                                    &bitmap.rgba,
                                );
                                let id = LibraryStore::doc_id(&path_str);
                                self.cover_textures.remove(&id);
                                tab.saved_cover = true;
                            }
                        }

                        // Upload directly to byte-budgeted DirectX/wgpu VRAM store (#2, #3, #8)!
                        if let Some(ref gpu) = self.gpu_renderer {
                            if let Ok(mut g) = gpu.lock() {
                                g.upload_page(
                                    GpuTexKey {
                                        tab_id,
                                        page_index: key.page_index,
                                        width_bucket: key.width_bucket,
                                        rotation: key.rotation,
                                        tile: None,
                                        annot_rev: key.annot_rev,
                                    },
                                    bitmap.width,
                                    bitmap.height,
                                    &bitmap.rgba,
                                );
                            }
                        } else {
                            let ci = egui::ColorImage::from_rgba_unmultiplied([bitmap.width, bitmap.height], &bitmap.rgba);
                            let tex = ctx.load_texture(
                                format!(
                                    "pg_{}_{}_{}_{:?}_{}",
                                    tab_id, key.page_index, key.width_bucket, key.tint_mode, key.annot_rev
                                ),
                                ci,
                                egui::TextureOptions::LINEAR,
                            );
                            tab.fallback_textures.insert(key.page_index, tex.clone());
                            tab.page_textures.put(key, tex);
                        }
                    }
                }
                WorkerReply::TileRendered { tab_id, key, bitmap } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.in_flight_tiles.remove(&key);
                        if let Some(ref gpu) = self.gpu_renderer {
                            if let Ok(mut g) = gpu.lock() {
                                g.upload_page(
                                    GpuTexKey {
                                        tab_id,
                                        page_index: key.page_index,
                                        width_bucket: key.full_width_px,
                                        rotation: key.rotation,
                                        tile: Some(key.tile),
                                        annot_rev: key.annot_rev,
                                    },
                                    bitmap.width,
                                    bitmap.height,
                                    &bitmap.rgba,
                                );
                            }
                        }
                    }
                }
                WorkerReply::HighlightMaskReady {
                    tab_id,
                    page_index,
                    rotation,
                    annot_rev,
                    bitmap,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.in_flight_hl_masks.remove(&(page_index, annot_rev));
                        if let Some(ref gpu) = self.gpu_renderer {
                            if let Ok(mut g) = gpu.lock() {
                                g.upload_highlight(
                                    GpuHlKey {
                                        tab_id,
                                        page_index,
                                        rotation,
                                        annot_rev,
                                    },
                                    bitmap.width,
                                    bitmap.height,
                                    &bitmap.rgba,
                                );
                            }
                        }
                    }
                }
                WorkerReply::OcrBitmapReady {
                    tab_id,
                    page_index,
                    rotation,
                    bitmap,
                } => {
                    if let Some(tab) = self.tabs.iter().find(|t| t.tab_id == tab_id) {
                        if let Some(&(pw, ph)) = tab.page_sizes.get(page_index) {
                            self.ocr_worker.enqueue(OcrRequest {
                                tab_id,
                                file_hash: tab.file_hash.clone(),
                                page_index,
                                page_w: pw,
                                page_h: ph,
                                rotation,
                                bmp_w: bitmap.width as u32,
                                bmp_h: bitmap.height as u32,
                                rgba: bitmap.rgba,
                            });
                        }
                    }
                }
                WorkerReply::ThumbRendered {
                    tab_id,
                    page_index,
                    bitmap,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.in_flight_thumbs.remove(&page_index);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([bitmap.width, bitmap.height], &bitmap.rgba);
                        let tex = ctx.load_texture(
                            format!("thumb_{}_{}", tab_id, page_index),
                            ci,
                            egui::TextureOptions::LINEAR,
                        );
                        tab.thumb_textures.insert(page_index, tex);
                    }
                }
                WorkerReply::CharsExtracted {
                    tab_id,
                    page_index,
                    chars,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.in_flight_chars.remove(&page_index);
                        let meaningful = meaningful_char_count(&chars);
                        let ph = tab.page_sizes.get(page_index).map(|s| s.1).unwrap_or(792.0);
                        let needs_ocr = meaningful < 80
                            || (meaningful < 220 && native_text_vertical_coverage(&chars, ph) < 0.14);
                        tab.page_chars.insert(page_index, chars);
                        if needs_ocr
                            && !tab.ocr_in_flight.contains(&page_index)
                            && !tab.ocr_completed.contains(&page_index)
                        {
                            tab.ocr_in_flight.insert(page_index);
                            self.worker.send(WorkerCmd::RenderForOcr {
                                tab_id,
                                page_index,
                                rotation: tab.rotation_deg,
                            });
                        }
                    }
                }
                WorkerReply::SearchBatch {
                    tab_id,
                    query,
                    search_gen,
                    hits,
                    done,
                } => {
                    let is_active = self.tabs.get(self.active_tab).is_some_and(|t| t.tab_id == tab_id);
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        if search_gen != tab.search_gen {
                            continue;
                        }
                        let had_zero = tab.search_hits.is_empty();
                        tab.search_hits.extend(hits);
                        if done {
                            tab.search_running = false;
                        }
                        if is_active {
                            if had_zero && !tab.search_hits.is_empty() {
                                tab.search_cursor = 0;
                                let pg = tab.search_hits[0].page_index;
                                tab.jump_to_page(pg, true);
                            }
                            let count = tab.search_hits.len();
                            if done {
                                self.status_msg = format!("Found {count} match(es) for '{query}'");
                            } else {
                                self.status_msg = format!("Searching... {count} match(es) so far");
                            }
                        }
                    }
                }
                WorkerReply::Saved {
                    tab_id,
                    dest_path,
                    reloaded,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.saving = false;
                        tab.path = dest_path.clone();
                        if let Some(stem) = dest_path.file_stem() {
                            tab.title = stem.to_string_lossy().to_string();
                        }
                        tab.annotations = reloaded.saved_annotations;
                        tab.signatures = reloaded.signatures;
                        tab.file_hash = OcrDiskCache::file_fingerprint_hash(&dest_path);
                        tab.next_annot_id = tab.annotations.iter().map(|a| a.id).max().unwrap_or(99) + 1;
                        tab.annot_rev += 1;
                        tab.page_textures.clear();
                        tab.in_flight_renders.clear();
                        tab.in_flight_tiles.clear();
                        tab.in_flight_hl_masks.clear();
                        tab.thumb_textures.clear();
                        tab.in_flight_thumbs.clear();
                        tab.page_forms.clear();
                        tab.in_flight_forms.clear();
                        if let Some(ref gpu) = self.gpu_renderer {
                            if let Ok(mut g) = gpu.lock() {
                                g.drop_tab(tab_id);
                            }
                        }
                        tab.dirty = false;
                        tab.external_change_detected = false;
                        tab.file_fingerprint = file_fingerprint(&dest_path);
                        tab.last_disk_check = Instant::now();
                        tab.editing_freetext_id = None;
                        tab.pending_recovery = None;
                        let path_str = dest_path.to_string_lossy().to_string();
                        self.library.clear_recovery_snapshot(&path_str);
                        self.library.upsert_opened(
                            &dest_path,
                            &tab.title,
                            tab.page_sizes.len(),
                            reloaded.security.file_bytes,
                        );
                        self.library.save_custom_toc(&path_str, &tab.bookmarks);
                        self.library.update_last_page(&path_str, tab.current_page);
                        self.status_msg = format!("Saved '{}'", dest_path.display());
                    }
                }
                WorkerReply::SaveError { tab_id, message } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                        tab.saving = false;
                    }
                    self.status_msg = format!("Error: {message}");
                }
                WorkerReply::PrintFinished { result } => match result {
                    Ok(n) => self.status_msg = format!("Printed {n} page(s) cleanly"),
                    Err(e) => self.status_msg = format!("Print error: {e}"),
                },
            }
        }
    }

    fn poll_live_file_changes(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        if tab.saving || tab.last_disk_check.elapsed() < Duration::from_millis(1500) {
            return;
        }
        tab.last_disk_check = Instant::now();
        let current_fp = file_fingerprint(&tab.path);
        if current_fp.0 > 0 && current_fp != tab.file_fingerprint {
            if !tab.dirty {
                tab.file_fingerprint = current_fp;
                let tid = tab.tab_id;
                self.worker.send(WorkerCmd::ReloadDoc { tab_id: tid });
            } else {
                tab.external_change_detected = true;
            }
        }
    }

    fn reload_active_live_file(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        let tid = tab.tab_id;
        tab.external_change_detected = false;
        self.status_msg = "Reloading live PDF from disk...".into();
        self.worker.send(WorkerCmd::ReloadDoc { tab_id: tid });
    }

    fn poll_ocr_and_tts(&mut self) {
        for reply in self.ocr_worker.drain_replies() {
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == reply.tab_id) {
                tab.ocr_in_flight.remove(&reply.page_index);
                if reply.cancelled {
                    // Page was superseded by fast scrolling — leave uncompleted so returning to it runs OCR!
                    continue;
                }
                tab.ocr_completed.insert(reply.page_index);
                let found_chars = reply.chars.len();
                if found_chars > 0 {
                    let merged = match tab.page_chars.get(&reply.page_index) {
                        Some(existing) => merge_native_and_ocr_chars(existing, reply.chars),
                        None => reply.chars,
                    };
                    tab.page_chars.insert(reply.page_index, merged);
                    if self.read_aloud_state.waiting_for_ocr == Some((reply.tab_id, reply.page_index)) {
                        self.read_aloud_state.waiting_for_ocr = None;
                        self.start_read_aloud_current_page();
                    }
                }
            }
        }

        for ev in self.read_aloud.drain_events() {
            match ev {
                TtsEvent::Finished(seq) => {
                    if self.read_aloud_state.active
                        && self.read_aloud_state.playing
                        && seq == self.read_aloud_state.seq_id
                    {
                        if self.read_aloud_state.cursor + 1 < self.read_aloud_state.segments.len() {
                            self.read_aloud_state.cursor += 1;
                            self.speak_current_segment();
                        } else {
                            let next_pg = self
                                .tabs
                                .iter()
                                .find(|t| t.tab_id == self.read_aloud_state.tab_id)
                                .and_then(|t| {
                                    let cur = self
                                        .read_aloud_state
                                        .segments
                                        .last()
                                        .map(|s| s.page_index)
                                        .unwrap_or(t.current_page);
                                    if cur + 1 < t.page_sizes.len() {
                                        Some(cur + 1)
                                    } else {
                                        None
                                    }
                                });
                            if let Some(pg) = next_pg {
                                if let Some(tab) = self
                                    .tabs
                                    .iter_mut()
                                    .find(|t| t.tab_id == self.read_aloud_state.tab_id)
                                {
                                    tab.jump_to_page(pg, false);
                                }
                                self.start_read_aloud_current_page();
                            } else {
                                self.read_aloud_state.playing = false;
                                self.read_aloud_state.paused = false;
                                self.status_msg = "Finished reading aloud".into();
                            }
                        }
                    }
                }
                TtsEvent::Error(e) => {
                    self.read_aloud_state.active = false;
                    self.read_aloud_state.playing = false;
                    self.status_msg = e;
                }
            }
        }
    }

    fn start_read_aloud_current_page(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        let tab_id = tab.tab_id;
        let pg = tab.current_page;
        let segs = tab
            .page_chars
            .get(&pg)
            .map(|c| build_speech_segments(pg, c))
            .unwrap_or_default();
        if segs.is_empty() {
            if !tab.ocr_in_flight.contains(&pg) {
                tab.ocr_in_flight.insert(pg);
                self.worker.send(WorkerCmd::RenderForOcr {
                    tab_id,
                    page_index: pg,
                    rotation: tab.rotation_deg,
                });
            }
            self.read_aloud_state.active = true;
            self.read_aloud_state.tab_id = tab_id;
            self.read_aloud_state.waiting_for_ocr = Some((tab_id, pg));
            self.status_msg = "Recognizing text via Windows 11 OCR for Read Aloud...".into();
            return;
        }
        self.read_aloud_state.active = true;
        self.read_aloud_state.playing = true;
        self.read_aloud_state.paused = false;
        self.read_aloud_state.tab_id = tab_id;
        self.read_aloud_state.segments = segs;
        self.read_aloud_state.cursor = 0;
        self.read_aloud_state.waiting_for_ocr = None;
        self.speak_current_segment();
    }

    fn start_read_aloud_text(&mut self, page_index: usize, text: String, quads: Vec<PdfRect>) {
        if self.on_home || self.active_tab >= self.tabs.len() || text.trim().is_empty() {
            return;
        }
        let tab_id = self.tabs[self.active_tab].tab_id;
        self.read_aloud_state.active = true;
        self.read_aloud_state.playing = true;
        self.read_aloud_state.paused = false;
        self.read_aloud_state.tab_id = tab_id;
        self.read_aloud_state.segments = vec![SpeechSegment {
            page_index,
            text,
            rects: quads,
        }];
        self.read_aloud_state.cursor = 0;
        self.read_aloud_state.waiting_for_ocr = None;
        self.speak_current_segment();
    }

    fn speak_current_segment(&mut self) {
        if let Some(seg) = self.read_aloud_state.segments.get(self.read_aloud_state.cursor) {
            self.read_aloud_state.seq_id += 1;
            self.read_aloud_state.playing = true;
            self.read_aloud_state.paused = false;
            self.read_aloud
                .speak(seg.text.clone(), self.read_aloud_state.rate, self.read_aloud_state.seq_id);
        }
    }

    fn stop_read_aloud(&mut self) {
        self.read_aloud.stop();
        self.read_aloud_state.active = false;
        self.read_aloud_state.playing = false;
        self.read_aloud_state.paused = false;
        self.read_aloud_state.segments.clear();
        self.read_aloud_state.waiting_for_ocr = None;
    }

    fn save_active_tab(&mut self, save_as: bool) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        if self.tabs[self.active_tab].saving {
            return;
        }
        // Save-conflict detection (#4): if disk changed externally while user has unsaved edits, prompt first!
        if !save_as && self.tabs[self.active_tab].external_change_detected {
            let t = &self.tabs[self.active_tab];
            self.disk_conflict_modal = Some((t.tab_id, t.path.clone()));
            return;
        }
        self.save_active_tab_force(save_as);
    }

    fn save_active_tab_force(&mut self, save_as: bool) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let target_path = if save_as {
            let default_name = format!("{}.pdf", self.tabs[self.active_tab].title);
            match rfd::FileDialog::new()
                .set_title("Save PDF As")
                .set_file_name(&default_name)
                .add_filter("PDF Documents", &["pdf"])
                .save_file()
            {
                Some(p) => p,
                None => return,
            }
        } else {
            self.tabs[self.active_tab].path.clone()
        };

        let tab = &mut self.tabs[self.active_tab];
        tab.saving = true;
        let form_edits: Vec<FormFieldInfo> = tab
            .page_forms
            .values()
            .flat_map(|v| v.iter().filter(|f| f.modified).cloned())
            .collect();
        self.status_msg = format!("Saving & pre-flight verifying '{}'...", target_path.display());
        self.worker.send(WorkerCmd::SaveDoc {
            tab_id: tab.tab_id,
            dest_path: target_path,
            annotations: tab.annotations.clone(),
            form_edits,
        });
    }

    fn apply_pending_redactions_active_tab(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let reds: Vec<(usize, PdfRect)> = tab
            .annotations
            .iter()
            .filter(|a| !a.is_deleted)
            .filter_map(|a| match a.kind {
                AnnotationKind::Redaction { rect, applied: false } => Some((a.page_index, rect)),
                _ => None,
            })
            .collect();
        if reds.is_empty() {
            self.status_msg = "No pending redaction boxes on this PDF — select Permanent Redact tool first.".into();
            return;
        }
        let tid = tab.tab_id;
        self.status_msg = format!("Applying {} permanent redaction(s)...", reds.len());
        self.worker.send(WorkerCmd::ApplyRedactions {
            tab_id: tid,
            redactions: reds,
        });
    }

    fn strip_metadata_active_tab(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let default_name = format!("{} - Clean.pdf", tab.title);
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("Save Metadata-Free PDF")
            .set_file_name(&default_name)
            .add_filter("PDF Documents", &["pdf"])
            .save_file()
        {
            let tid = tab.tab_id;
            self.status_msg = "Stripping all PDF metadata...".into();
            self.worker.send(WorkerCmd::StripMetadata {
                tab_id: tid,
                dest_path: dest,
            });
        }
    }

    fn export_annotated_pages_active_tab(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let mut pages: Vec<usize> = tab
            .annotations
            .iter()
            .filter(|a| !a.is_deleted)
            .map(|a| a.page_index)
            .chain(tab.bookmarks.iter().map(|b| b.page_index))
            .collect();
        pages.sort_unstable();
        pages.dedup();
        if pages.is_empty() {
            self.status_msg = "No annotated or bookmarked pages yet to export.".into();
            return;
        }
        let default_name = format!("{} - Study Guide ({} pp).pdf", tab.title, pages.len());
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("Export Annotated & Bookmarked Pages")
            .set_file_name(&default_name)
            .add_filter("PDF Documents", &["pdf"])
            .save_file()
        {
            self.worker.send(WorkerCmd::ExportSelectedPages {
                tab_id: tab.tab_id,
                dest_path: dest,
                page_indices: pages,
                annotations: tab.annotations.clone(),
            });
        }
    }

    fn flatten_annotations_active_tab(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let default_name = format!("{} - Flattened.pdf", tab.title);
        if let Some(dest) = rfd::FileDialog::new()
            .set_title("Save Flattened PDF Copy")
            .set_file_name(&default_name)
            .add_filter("PDF Documents", &["pdf"])
            .save_file()
        {
            let form_edits: Vec<FormFieldInfo> = tab
                .page_forms
                .values()
                .flat_map(|v| v.iter().filter(|f| f.modified).cloned())
                .collect();
            self.worker.send(WorkerCmd::FlattenAnnotations {
                tab_id: tab.tab_id,
                dest_path: dest,
                annotations: tab.annotations.clone(),
                form_edits,
            });
        }
    }

    fn stamp_signature_on_active_page(&mut self, png_bytes: Vec<u8>, w: u32, h: u32) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let tab = &mut self.tabs[self.active_tab];
        let page = tab.current_page;
        let (pw, ph) = tab.page_sizes.get(page).copied().unwrap_or((612.0, 792.0));
        let aspect = (h as f32 / w.max(1) as f32).clamp(0.15, 2.0);
        let draw_w = 180.0_f32.min(pw * 0.45);
        let draw_h = (draw_w * aspect).max(32.0);
        let pt = PdfPt::new(((pw - draw_w) * 0.5).max(32.0), (ph * 0.65).min(ph - draw_h - 32.0));

        tab.undo.record("Stamp Signature", &tab.annotations, &tab.bookmarks);
        let id = tab.next_annot_id;
        tab.next_annot_id += 1;
        tab.annotations.push(Annotation {
            id,
            page_index: page,
            native_annot_index: None,
            is_new: true,
            is_modified: false,
            is_deleted: false,
            kind: AnnotationKind::ImageStamp {
                rect: PdfRect::new(pt.x, pt.y, draw_w, draw_h),
                width_px: w,
                height_px: h,
                png_bytes,
            },
        });
        tab.selected_annot_id = Some(id);
        tab.dirty = true;
        self.active_tool = Tool::Select;
        self.status_msg = "Placed signature on page — drag to position or corner-resize".into();
    }

    fn paste_clipboard_image(&mut self, page_override: Option<usize>, pt_override: Option<PdfPt>) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let img = match read_clipboard_image() {
            Ok(i) => i,
            Err(msg) => {
                self.status_msg = msg;
                return;
            }
        };

        let w = img.width_px;
        let h = img.height_px;
        let tab = &mut self.tabs[self.active_tab];
        let page = page_override.unwrap_or(tab.current_page);
        let (pw, ph) = tab.page_sizes.get(page).copied().unwrap_or((612.0, 792.0));
        let aspect = (h as f32 / w.max(1) as f32).clamp(0.15, 5.0);
        let draw_w = (w as f32 * 0.45).clamp(120.0, (pw * 0.65).max(160.0));
        let draw_h = (draw_w * aspect).min((ph * 0.7).max(120.0));
        let pt = pt_override.unwrap_or_else(|| {
            PdfPt::new(((pw - draw_w) * 0.5).max(24.0), ((ph - draw_h) * 0.25).max(40.0))
        });

        tab.undo.record("Paste Clipboard Image", &tab.annotations, &tab.bookmarks);
        let id = tab.next_annot_id;
        tab.next_annot_id += 1;
        tab.annotations.push(Annotation {
            id,
            page_index: page,
            native_annot_index: None,
            is_new: true,
            is_modified: false,
            is_deleted: false,
            kind: AnnotationKind::ImageStamp {
                rect: PdfRect::new(pt.x, pt.y, draw_w, draw_h),
                width_px: w,
                height_px: h,
                png_bytes: img.png_bytes,
            },
        });
        tab.selected_annot_id = Some(id);
        tab.dirty = true;
        self.active_tool = Tool::Select;
        self.status_msg = format!("Pasted image ({w}×{h}) — drag to move or corner-resize");
    }

    fn run_active_search(&mut self) {
        if self.on_home || self.active_tab >= self.tabs.len() {
            return;
        }
        let q = self.tabs[self.active_tab].search_query.trim().to_string();
        let gen = self.worker.bump_search_generation();
        if q.is_empty() {
            for t in &mut self.tabs {
                t.search_hits.clear();
                t.search_cursor = 0;
                t.search_running = false;
            }
            return;
        }
        let opts = self.search_options;
        if self.search_all_tabs {
            for t in &mut self.tabs {
                t.search_query = q.clone();
                t.search_hits.clear();
                t.search_cursor = 0;
                t.search_gen = gen;
                t.search_running = true;
                self.worker.send(WorkerCmd::Search {
                    tab_id: t.tab_id,
                    query: q.clone(),
                    options: opts,
                    search_gen: gen,
                    candidate_pages: Vec::new(),
                });
            }
            self.status_msg = format!("Streaming search across {} tab(s) for '{q}'...", self.tabs.len());
        } else {
            let tab = &mut self.tabs[self.active_tab];
            tab.search_hits.clear();
            tab.search_cursor = 0;
            tab.search_gen = gen;
            tab.search_running = true;
            let tid = tab.tab_id;
            self.status_msg = format!("Streaming search for '{q}'...");
            self.worker.send(WorkerCmd::Search {
                tab_id: tid,
                query: q,
                options: opts,
                search_gen: gen,
                candidate_pages: Vec::new(),
            });
        }
    }

    fn close_tab_at(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(i);
        self.worker.send(WorkerCmd::CloseDoc { tab_id: removed.tab_id });
        if let Some(ref gpu) = self.gpu_renderer {
            if let Ok(mut g) = gpu.lock() {
                g.drop_tab(removed.tab_id);
            }
        }
        if let Some(st) = self.split_tab {
            if st == i {
                self.split_tab = None;
            } else if st > i {
                self.split_tab = Some(st - 1);
            }
        }
        if self.tabs.is_empty() {
            self.on_home = true;
            self.active_tab = 0;
            self.split_tab = None;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        if self.split_tab == Some(self.active_tab) {
            self.split_tab = None;
        }
        self.persist_session_now();
    }

    fn handle_global_shortcuts_and_pinch(&mut self, ctx: &egui::Context) {
        // Real Windows 11 Multi-Touch Pinch-to-Zoom & Two-Finger Pan!
        if !self.on_home && self.active_tab < self.tabs.len() {
            if let Some(mt) = ctx.input(|i| i.multi_touch()) {
                self.pinch_active = true;
                self.active_drag = ActiveDrag::None;
                let tab = &mut self.tabs[self.active_tab];
                if (mt.zoom_delta - 1.0).abs() > 0.004 {
                    let next = ((tab.zoom_percent as f32) * mt.zoom_delta).clamp(25.0, 400.0).round() as u32;
                    if next != tab.zoom_percent {
                        tab.zoom_percent = next;
                        tab.fit_mode = ZoomFitMode::Custom;
                    }
                }
                if mt.translation_delta.length_sq() > 0.25 {
                    tab.scroll_offset.x = (tab.scroll_offset.x - mt.translation_delta.x).max(0.0);
                    tab.scroll_offset.y = (tab.scroll_offset.y - mt.translation_delta.y).max(0.0);
                    tab.pending_scroll_offset = Some(tab.scroll_offset);
                }
            } else {
                self.pinch_active = false;
            }
        }

        // Standard keyboard navigation, Navigation History (Alt+Left/Right & Mouse Extra1/2), Print & Bookmark
        if !self.on_home && self.active_tab < self.tabs.len() && !ctx.wants_keyboard_input() {
            let (
                pg_up,
                pg_dn,
                k_home,
                k_end,
                k_z0,
                k_zin,
                k_zout,
                k_close,
                nav_back,
                nav_fwd,
                k_print,
                k_bookmark,
            ) = ctx.input(|i| {
                let ctrl = i.modifiers.ctrl || i.modifiers.command;
                let alt = i.modifiers.alt;
                (
                    i.key_pressed(Key::PageUp),
                    i.key_pressed(Key::PageDown),
                    !ctrl && !alt && i.key_pressed(Key::Home),
                    !ctrl && !alt && i.key_pressed(Key::End),
                    ctrl && i.key_pressed(Key::Num0),
                    ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)),
                    ctrl && i.key_pressed(Key::Minus),
                    ctrl && i.key_pressed(Key::W),
                    (alt && i.key_pressed(Key::ArrowLeft)) || i.pointer.button_clicked(egui::PointerButton::Extra1),
                    (alt && i.key_pressed(Key::ArrowRight)) || i.pointer.button_clicked(egui::PointerButton::Extra2),
                    ctrl && i.key_pressed(Key::P),
                    ctrl && i.key_pressed(Key::D),
                )
            });

            if k_close {
                self.close_tab_at(self.active_tab);
                return;
            }
            if k_print {
                self.print_active_tab();
                return;
            }
            if k_bookmark {
                self.add_quick_bookmark_current_page();
            }
            let step_pages = if self.prefs.two_page_spread { 2 } else { 1 };
            let tab = &mut self.tabs[self.active_tab];
            let max_pg = tab.page_sizes.len().saturating_sub(1);
            if nav_back && tab.navigate_back() {
                self.status_msg = format!("Back to page {}", tab.current_page + 1);
            } else if nav_fwd && tab.navigate_forward() {
                self.status_msg = format!("Forward to page {}", tab.current_page + 1);
            } else if pg_up && tab.current_page > 0 {
                let next = tab.current_page.saturating_sub(step_pages);
                tab.jump_to_page(next, false);
            } else if pg_dn && tab.current_page < max_pg {
                let next = (tab.current_page + step_pages).min(max_pg);
                tab.jump_to_page(next, false);
            } else if k_home && tab.current_page != 0 {
                tab.jump_to_page(0, true);
            } else if k_end && tab.current_page != max_pg {
                tab.jump_to_page(max_pg, true);
            }
            if k_z0 {
                tab.zoom_percent = 100;
                tab.zoom_spring.target = 100.0;
                tab.fit_mode = ZoomFitMode::Custom;
                self.worker.bump_render_generation();
            } else if k_zin {
                tab.zoom_percent = (tab.zoom_percent + 20).min(500);
                tab.zoom_spring.target = tab.zoom_percent as f32;
                tab.fit_mode = ZoomFitMode::Custom;
                self.worker.bump_render_generation();
            } else if k_zout {
                tab.zoom_percent = tab.zoom_percent.saturating_sub(20).max(25);
                tab.zoom_spring.target = tab.zoom_percent as f32;
                tab.fit_mode = ZoomFitMode::Custom;
                self.worker.bump_render_generation();
            }
        }

        let typing_active = ctx.wants_keyboard_input()
            || self.toc_editor.open
            || self.ctx_menu.editor_open
            || self.shortcuts_editor_open
            || self.diagnostics_open
            || self.command_palette.open
            || self.signature_pad.open
            || self.password_prompt.is_some()
            || self.disk_conflict_modal.is_some()
            || self.on_home
            || self
                .tabs
                .get(self.active_tab)
                .and_then(|t| t.editing_freetext_id)
                .is_some();

        let win32_ctrl_v = take_ctrl_v_pressed();
        let win32_ctrl_c = take_ctrl_c_pressed();

        let (
            ctrl,
            shift,
            open_k,
            save_k,
            find_k,
            paste_k,
            copy_k,
            read_aloud_k,
            undo_k,
            redo_k,
            full_k,
            zen_k,
            palette_k,
            hide_annots_k,
            esc_k,
            del_k,
            radial_k,
            digit,
        ) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;
            let ev_copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let digit = if !typing_active && !ctrl && !i.modifiers.alt {
                if i.key_pressed(Key::Num1) {
                    Some(1u8)
                } else if i.key_pressed(Key::Num2) {
                    Some(2)
                } else if i.key_pressed(Key::Num3) {
                    Some(3)
                } else if i.key_pressed(Key::Num4) {
                    Some(4)
                } else if i.key_pressed(Key::Num5) {
                    Some(5)
                } else if i.key_pressed(Key::Num6) {
                    Some(6)
                } else if i.key_pressed(Key::Num7) {
                    Some(7)
                } else if i.key_pressed(Key::Num8) {
                    Some(8)
                } else if i.key_pressed(Key::Num9) {
                    Some(9)
                } else {
                    None
                }
            } else {
                None
            };
            (
                ctrl,
                shift,
                ctrl && i.key_pressed(Key::O),
                ctrl && i.key_pressed(Key::S),
                ctrl && i.key_pressed(Key::F),
                !typing_active && (win32_ctrl_v || (ctrl && i.key_pressed(Key::V))),
                !typing_active && (win32_ctrl_c || ev_copy),
                ctrl && shift && i.key_pressed(Key::U),
                ctrl && i.key_pressed(Key::Z) && !typing_active,
                ctrl && i.key_pressed(Key::Y) && !typing_active,
                i.key_pressed(Key::F11),
                i.key_pressed(Key::F10),
                (ctrl && i.key_pressed(Key::K)) || (ctrl && shift && i.key_pressed(Key::P)),
                ctrl && shift && i.key_pressed(Key::H),
                i.key_pressed(Key::Escape),
                (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) && !typing_active,
                !typing_active && !ctrl && !i.modifiers.alt && i.key_pressed(Key::Q),
                digit,
            )
        });

        if palette_k {
            self.command_palette.open = !self.command_palette.open;
            if self.command_palette.open {
                self.command_palette.query.clear();
                self.command_palette.selected_idx = 0;
                self.command_palette.focus_input = true;
            }
        }
        if zen_k && !self.on_home {
            self.zen_mode = !self.zen_mode;
            self.status_msg = if self.zen_mode {
                "Zen Reading Mode — move cursor to top edge or press F10 / Esc to exit".into()
            } else {
                "Exited Zen Mode".into()
            };
        }
        if hide_annots_k && !self.on_home {
            self.prefs.hide_all_annotations = !self.prefs.hide_all_annotations;
            self.library.save_prefs(&self.prefs);
            self.status_msg = if self.prefs.hide_all_annotations {
                "Annotations hidden (Active Recall mode · Ctrl+Shift+H to show)".into()
            } else {
                "Annotations visible".into()
            };
        }

        if open_k {
            self.open_pdf_dialog();
        }
        if save_k && !self.on_home {
            self.save_active_tab(shift);
        }
        if find_k && !self.on_home {
            self.search_open = !self.search_open;
        }
        if paste_k && !self.on_home {
            self.paste_clipboard_image(None, None);
        }
        if copy_k && !self.on_home && self.active_tab < self.tabs.len() {
            if let Some(sel) = self.tabs[self.active_tab].text_selection.as_ref() {
                match copy_text_to_clipboard(&sel.text) {
                    Ok(()) => self.status_msg = format!("Copied {} characters to clipboard", sel.text.len()),
                    Err(e) => self.status_msg = e,
                }
            }
        }
        if read_aloud_k && !self.on_home {
            if self.read_aloud_state.active {
                self.stop_read_aloud();
            } else {
                self.start_read_aloud_current_page();
            }
        }
        if radial_k && !self.on_home {
            self.radial_wheel.open = !self.radial_wheel.open;
            self.radial_wheel.center = ctx
                .input(|i| i.pointer.hover_pos())
                .unwrap_or_else(|| ctx.screen_rect().center());
        }
        if undo_k && !self.on_home && self.active_tab < self.tabs.len() {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(prev) = tab.undo.undo(&tab.annotations, &tab.bookmarks) {
                tab.annotations = prev.annotations;
                tab.bookmarks = prev.bookmarks;
                tab.annot_rev += 1;
                tab.dirty = true;
                self.status_msg = format!("Undid: {}", prev.label);
            }
        }
        if redo_k && !self.on_home && self.active_tab < self.tabs.len() {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(next) = tab.undo.redo(&tab.annotations, &tab.bookmarks) {
                tab.annotations = next.annotations;
                tab.bookmarks = next.bookmarks;
                tab.annot_rev += 1;
                tab.dirty = true;
                self.status_msg = format!("Redid: {}", next.label);
            }
        }
        if full_k {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if esc_k {
            if self.zen_mode {
                self.zen_mode = false;
            }
            if self.fullscreen {
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            self.ctx_menu.open = false;
            self.palette_open = false;
            self.open_flyout = None;
            self.radial_wheel.open = false;
            self.define_popover.open = false;
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.editing_freetext_id = None;
            }
        }
        if del_k && !self.on_home && self.active_tab < self.tabs.len() {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(sid) = tab.selected_annot_id.take() {
                tab.undo.record("Delete Annotation", &tab.annotations, &tab.bookmarks);
                if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == sid) {
                    a.is_deleted = true;
                    a.is_modified = true;
                    tab.annot_rev += 1;
                    tab.dirty = true;
                    self.status_msg = "Deleted annotation (Ctrl+Z to undo, Ctrl+S to save)".into();
                }
            }
        }
        if let Some(d) = digit {
            if let Some(tool) = Tool::from_shortcut_digit(d, &self.prefs.shortcut_slots) {
                self.palette_open = false;
                self.set_tool_with_toast(tool, Some(d));
                self.status_msg = format!("Shortcut [{d}]: {}", tool.label());
            }
        }

        // Smooth single-step Ctrl + Wheel / Trackpad pinch zoom (up to 500% with tiled rendering #3 + spring #23!)
        if !self.on_home && self.active_tab < self.tabs.len() {
            let zoom_factor = ctx.input(|i| i.zoom_delta());
            if (zoom_factor - 1.0).abs() > 0.005 {
                let tab = &mut self.tabs[self.active_tab];
                tab.zoom_percent = ((tab.zoom_percent as f32) * zoom_factor).clamp(25.0, 500.0).round() as u32;
                tab.zoom_spring.target = tab.zoom_percent as f32;
                tab.fit_mode = ZoomFitMode::Custom;
                self.worker.bump_render_generation();
            } else if ctrl {
                let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
                if scroll_y.abs() > 1.0 {
                    let tab = &mut self.tabs[self.active_tab];
                    let step = if scroll_y > 0.0 { 15i32 } else { -15i32 };
                    tab.zoom_percent = (tab.zoom_percent as i32 + step).clamp(25, 500) as u32;
                    tab.zoom_spring.target = tab.zoom_percent as f32;
                    tab.fit_mode = ZoomFitMode::Custom;
                    self.worker.bump_render_generation();
                }
            }
        }
    }

    fn apply_reader_events(&mut self, events: Vec<ReaderEvent>) {
        for ev in events {
            match ev {
                ReaderEvent::AddAnnotation(annot, label) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        let affects_bitmap = matches!(
                            annot.kind,
                            AnnotationKind::Highlight { .. }
                                | AnnotationKind::FreehandHighlight { .. }
                        );
                        tab.undo.record(label, &tab.annotations, &tab.bookmarks);
                        tab.annotations.push(annot);
                        tab.dirty = true;
                        if affects_bitmap {
                            tab.annot_rev += 1;
                        }
                    }
                }
                ReaderEvent::EraseAt(page, pt) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        let tol = if self.prefs.touch_mode { 16.0 } else { 10.0 };
                        if let Some(idx) = tab
                            .annotations
                            .iter()
                            .rposition(|a| a.page_index == page && a.hit_test(pt, tol))
                        {
                            let was_saved = !tab.annotations[idx].is_new;
                            let affects_bitmap = was_saved
                                || matches!(
                                    tab.annotations[idx].kind,
                                    AnnotationKind::Highlight { .. }
                                        | AnnotationKind::FreehandHighlight { .. }
                                );
                            tab.undo.record("Erase Annotation", &tab.annotations, &tab.bookmarks);
                            tab.annotations[idx].is_deleted = true;
                            tab.annotations[idx].is_modified = true;
                            if tab.selected_annot_id == Some(tab.annotations[idx].id) {
                                tab.selected_annot_id = None;
                            }
                            tab.dirty = true;
                            if affects_bitmap {
                                tab.annot_rev += 1;
                            }
                            self.status_msg = if was_saved {
                                "Erased saved PDF annotation — press Ctrl+S to save (Ctrl+Z to undo)".into()
                            } else {
                                "Erased annotation".into()
                            };
                        }
                    }
                }
                ReaderEvent::SelectAnnotation(id) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.selected_annot_id = id;
                        if tab.editing_freetext_id.is_some() && tab.editing_freetext_id != id {
                            tab.editing_freetext_id = None;
                        }
                    }
                }
                ReaderEvent::EditExistingFreeText(id) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.selected_annot_id = Some(id);
                        tab.editing_freetext_id = Some(id);
                        tab.freetext_just_created = true;
                    }
                }
                ReaderEvent::RecolorAnnotation(id, new_col) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.undo.record("Recolor Annotation", &tab.annotations, &tab.bookmarks);
                        if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                            a.set_color(new_col);
                            tab.annot_rev += 1;
                            tab.dirty = true;
                            self.status_msg = format!("Changed annotation color to {}", new_col.color_name());
                        }
                    }
                }
                ReaderEvent::RecordUndo(lbl) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.undo.record(lbl, &tab.annotations, &tab.bookmarks);
                    }
                }
                ReaderEvent::MoveOrResizeAnnot { id, handle, dx, dy } => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                            if a.is_text_locked() {
                                continue;
                            }
                            let is_hl = matches!(a.kind, AnnotationKind::FreehandHighlight { .. });
                            if handle == DragHandle::Move {
                                a.move_by(dx, dy);
                            } else {
                                a.resize_by(handle, dx, dy);
                            }
                            tab.dirty = true;
                            if is_hl {
                                tab.annot_rev += 1;
                            }
                        }
                    }
                }
                ReaderEvent::DeleteAnnotation(id) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.undo.record("Delete Annotation", &tab.annotations, &tab.bookmarks);
                        if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                            a.is_deleted = true;
                            a.is_modified = true;
                            tab.annot_rev += 1;
                            tab.dirty = true;
                        }
                        if tab.selected_annot_id == Some(id) {
                            tab.selected_annot_id = None;
                        }
                        if tab.editing_freetext_id == Some(id) {
                            tab.editing_freetext_id = None;
                        }
                    }
                }
                ReaderEvent::StartWriteText(page, pt) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.undo.record("Write on PDF", &tab.annotations, &tab.bookmarks);
                        let id = tab.next_annot_id;
                        tab.next_annot_id += 1;
                        tab.annotations.push(Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::FreeText {
                                rect: PdfRect::new(pt.x, pt.y, 200.0, 32.0),
                                text: String::new(),
                                color: self.write_text_color,
                                font_size: self.write_text_size,
                                bold: self.prefs.text_bold,
                                italic: self.prefs.text_italic,
                                font_family: self.prefs.text_font,
                                bg_color: self.prefs.text_bg,
                            },
                        });
                        tab.selected_annot_id = Some(id);
                        tab.editing_freetext_id = Some(id);
                        tab.freetext_just_created = true;
                        tab.dirty = true;
                        self.status_msg = "Writing on PDF — 1-9 shortcuts paused while typing".into();
                    }
                }
                ReaderEvent::CommitWriteText => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(eid) = tab.editing_freetext_id.take() {
                            if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == eid) {
                                if let AnnotationKind::FreeText { text, .. } = &a.kind {
                                    if text.trim().is_empty() {
                                        a.is_deleted = true;
                                    }
                                }
                            }
                        }
                        self.status_msg = "Text placed on PDF — 1-9 shortcuts active".into();
                    }
                }
                ReaderEvent::RunContextAction(act, page, pt) => match act {
                    ContextAction::HighlightYellow => self.active_tool = Tool::Highlight1,
                    ContextAction::HighlightGreen => self.active_tool = Tool::Highlight2,
                    ContextAction::UnderlineTool => self.active_tool = Tool::Underline1,
                    ContextAction::WriteTextHere => {
                        self.apply_reader_events(vec![ReaderEvent::StartWriteText(page, pt)]);
                    }
                    ContextAction::AddStickyNote => {
                        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                            let id = tab.next_annot_id;
                            tab.next_annot_id += 1;
                            tab.undo.record("Sticky Note", &tab.annotations, &tab.bookmarks);
                            tab.annotations.push(Annotation {
                                id,
                                page_index: page,
                                native_annot_index: None,
                                is_new: true,
                                is_modified: false,
                                is_deleted: false,
                                kind: AnnotationKind::StickyNote {
                                    pos: pt,
                                    text: String::new(),
                                    color: Rgba::ORANGE_NOTE,
                                    expanded: true,
                                },
                            });
                            tab.dirty = true;
                        }
                    }
                    ContextAction::PasteClipboardImage => {
                        self.paste_clipboard_image(Some(page), Some(pt));
                    }
                    ContextAction::RunOcrPage => {
                        self.trigger_manual_ocr_current_page();
                    }
                    ContextAction::SelectTool(t) => self.active_tool = t,
                    ContextAction::ZoomIn => self.apply_reader_events(vec![ReaderEvent::ZoomIn]),
                    ContextAction::ZoomOut => self.apply_reader_events(vec![ReaderEvent::ZoomOut]),
                    ContextAction::QuickStamp(stamp) => {
                        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                            let id = tab.next_annot_id;
                            tab.next_annot_id += 1;
                            tab.undo.record("Quick Stamp", &tab.annotations, &tab.bookmarks);
                            tab.annotations.push(Annotation {
                                id,
                                page_index: page,
                                native_annot_index: None,
                                is_new: true,
                                is_modified: false,
                                is_deleted: false,
                                kind: AnnotationKind::FreeText {
                                    rect: PdfRect::new(pt.x, pt.y, 160.0, 28.0),
                                    text: stamp,
                                    color: Rgba::RED_INK,
                                    font_size: 16.0,
                                    bold: true,
                                    italic: false,
                                    font_family: TextFontFamily::Sans,
                                    bg_color: None,
                                },
                            });
                            tab.selected_annot_id = Some(id);
                            tab.dirty = true;
                        }
                    }
                },
                ReaderEvent::ContextConfigChanged => {
                    self.library.save_context_menu(&self.context_config);
                }
                ReaderEvent::PrefsChanged => {
                    self.library.save_prefs(&self.prefs);
                }
                ReaderEvent::SelectTool(tool) => {
                    self.set_tool_with_toast(tool, None);
                    self.status_msg = format!("Tool: {}", tool.label());
                }
                ReaderEvent::ZoomIn => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.zoom_percent = (tab.zoom_percent + 20).min(500);
                        tab.zoom_spring.target = tab.zoom_percent as f32;
                        tab.fit_mode = ZoomFitMode::Custom;
                        self.worker.bump_render_generation();
                    }
                }
                ReaderEvent::ZoomOut => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.zoom_percent = tab.zoom_percent.saturating_sub(20).max(25);
                        tab.zoom_spring.target = tab.zoom_percent as f32;
                        tab.fit_mode = ZoomFitMode::Custom;
                        self.worker.bump_render_generation();
                    }
                }
                ReaderEvent::ResetZoom => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.zoom_percent = 100;
                        tab.zoom_spring.target = 100.0;
                        tab.fit_mode = ZoomFitMode::Custom;
                        self.worker.bump_render_generation();
                    }
                }
                ReaderEvent::SetFitMode(mode) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.fit_mode = mode;
                        if mode == ZoomFitMode::FitPage {
                            tab.zoom_percent = 85;
                            tab.zoom_spring.target = 85.0;
                        }
                        self.worker.bump_render_generation();
                    }
                }
                ReaderEvent::PanScroll(delta) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.scroll_offset.x = (tab.scroll_offset.x - delta.x).max(0.0);
                        tab.scroll_offset.y = (tab.scroll_offset.y - delta.y).max(0.0);
                        tab.pending_scroll_offset = Some(tab.scroll_offset);
                    }
                }
                ReaderEvent::SetTextSelection(sel) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        tab.text_selection = sel;
                    }
                }
                ReaderEvent::CopySelectedText => {
                    if let Some(tab) = self.tabs.get(self.active_tab) {
                        if let Some(sel) = &tab.text_selection {
                            match copy_text_to_clipboard(&sel.text) {
                                Ok(()) => {
                                    self.status_msg = format!("Copied {} characters to clipboard", sel.text.len());
                                }
                                Err(e) => self.status_msg = e,
                            }
                        }
                    }
                }
                ReaderEvent::HighlightSelectedText => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(sel) = tab.text_selection.take() {
                            if !sel.quads.is_empty() {
                                tab.undo.record("Highlight Text", &tab.annotations, &tab.bookmarks);
                                let id = tab.next_annot_id;
                                tab.next_annot_id += 1;
                                tab.annotations.push(Annotation {
                                    id,
                                    page_index: sel.page,
                                    native_annot_index: None,
                                    is_new: true,
                                    is_modified: false,
                                    is_deleted: false,
                                    kind: AnnotationKind::Highlight {
                                        quads: sel.quads,
                                        color: self.prefs.hl1.color,
                                        quoted_text: sel.text,
                                    },
                                });
                                tab.annot_rev += 1;
                                tab.dirty = true;
                                self.status_msg = "Highlighted selected text (locked to text)".into();
                            }
                        }
                    }
                }
                ReaderEvent::UnderlineSelectedText => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(sel) = tab.text_selection.take() {
                            if !sel.quads.is_empty() {
                                tab.undo.record("Underline Text", &tab.annotations, &tab.bookmarks);
                                let id = tab.next_annot_id;
                                tab.next_annot_id += 1;
                                tab.annotations.push(Annotation {
                                    id,
                                    page_index: sel.page,
                                    native_annot_index: None,
                                    is_new: true,
                                    is_modified: false,
                                    is_deleted: false,
                                    kind: AnnotationKind::Underline {
                                        quads: sel.quads,
                                        color: self.prefs.ul1.color,
                                        thickness: self.prefs.ul1.thickness,
                                        quoted_text: sel.text,
                                    },
                                });
                                tab.dirty = true;
                                self.status_msg = "Underlined selected text (locked to text)".into();
                            }
                        }
                    }
                }
                ReaderEvent::ReadAloudSelectedText => {
                    let sel_opt = self
                        .tabs
                        .get(self.active_tab)
                        .and_then(|t| t.text_selection.clone());
                    if let Some(sel) = sel_opt {
                        self.start_read_aloud_text(sel.page, sel.text, sel.quads);
                    }
                }
                ReaderEvent::DefineSelectedText(anchor) => {
                    if let Some(sel) = self.tabs.get(self.active_tab).and_then(|t| t.text_selection.clone()) {
                        let word = clean_lookup_word(&sel.text);
                        if !word.is_empty() {
                            self.define_popover.open = true;
                            self.define_popover.loading = true;
                            self.define_popover.query_word = word.clone();
                            self.define_popover.anchor = anchor + Vec2::new(0.0, 38.0);
                            self.define_popover.result = None;
                            self.define_worker.lookup(&word);
                        }
                    }
                }
                ReaderEvent::ToggleStickyNote(id) => {
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if let Some(a) = tab.annotations.iter_mut().find(|a| a.id == id) {
                            if let AnnotationKind::StickyNote { expanded, .. } = &mut a.kind {
                                *expanded = !*expanded;
                            }
                        }
                    }
                }
                ReaderEvent::OpenSignaturePad => {
                    self.signature_pad.open = true;
                }
                ReaderEvent::ClickLink(dest) => match dest {
                    LinkDest::InternalPage(target_pg) => {
                        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                            tab.jump_to_page(target_pg, true);
                            self.status_msg =
                                format!("Jumped to page {} (Alt+Left to go back)", target_pg + 1);
                        }
                    }
                    LinkDest::ExternalUrl(url) => {
                        open_external_url(&url);
                        self.status_msg = format!("Opened link: {url}");
                    }
                },
            }
        }
    }

    fn draw_password_modal(&mut self, ctx: &egui::Context, p: &FluentPalette) {
        let mut submit: Option<(u64, PathBuf, String)> = None;
        let mut cancel = false;

        if let Some(pp) = &mut self.password_prompt {
            let mut open = true;
            egui::Window::new("Unlock Encrypted PDF")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(icon_text(icons::LOCK, 20.0, p.accent));
                        ui.label(
                            RichText::new(format!(
                                "Enter password for '{}'",
                                pp.path.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
                            ))
                            .strong(),
                        );
                    });
                    ui.add_space(8.0);
                    let resp = ui.add_sized(
                        [280.0, 28.0],
                        egui::TextEdit::singleline(&mut pp.draft)
                            .password(true)
                            .hint_text("Document password..."),
                    );
                    if let Some(err) = &pp.error {
                        ui.label(RichText::new(err).color(p.danger).size(12.0));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                            || ui
                                .add(
                                    egui::Button::new(RichText::new("Unlock").size(13.0).color(p.accent_text))
                                        .fill(p.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(5)),
                                )
                                .clicked()
                        {
                            submit = Some((pp.tab_id, pp.path.clone(), pp.draft.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if !open {
                cancel = true;
            }
        }

        if cancel {
            self.password_prompt = None;
        } else if let Some((tab_id, path, pwd)) = submit {
            self.worker.send(WorkerCmd::OpenDoc {
                tab_id,
                path,
                password: Some(pwd),
                skip_sandbox: false,
            });
        }
    }

    fn execute_palette_action(&mut self, ctx: &egui::Context, act: PaletteAction) {
        match act {
            PaletteAction::JumpToPage(pg) => {
                if !self.on_home && self.active_tab < self.tabs.len() {
                    self.tabs[self.active_tab].jump_to_page(pg, true);
                }
            }
            PaletteAction::ToggleZenMode => {
                if !self.on_home {
                    self.zen_mode = !self.zen_mode;
                }
            }
            PaletteAction::ToggleReadingRuler => {
                self.prefs.reading_ruler = !self.prefs.reading_ruler;
                self.library.save_prefs(&self.prefs);
                self.status_msg = if self.prefs.reading_ruler {
                    "Reading Ruler enabled (follows cursor & Up/Down arrows)".into()
                } else {
                    "Reading Ruler off".into()
                };
            }
            PaletteAction::ToggleTwoPageSpread => {
                self.prefs.two_page_spread = !self.prefs.two_page_spread;
                self.library.save_prefs(&self.prefs);
            }
            PaletteAction::ToggleSplitScreen => {
                if self.tabs.len() >= 2 {
                    if self.split_tab.is_some() {
                        self.split_tab = None;
                    } else {
                        self.split_tab = (0..self.tabs.len()).find(|&i| i != self.active_tab);
                    }
                    self.persist_session_now();
                } else {
                    self.status_msg = "Open at least 2 PDFs to use Split-Screen Compare".into();
                }
            }
            PaletteAction::ToggleTrimMargins => {
                self.prefs.trim_margins = !self.prefs.trim_margins;
                self.library.save_prefs(&self.prefs);
            }
            PaletteAction::ToggleHideAnnotations => {
                self.prefs.hide_all_annotations = !self.prefs.hide_all_annotations;
                self.library.save_prefs(&self.prefs);
            }
            PaletteAction::ToggleStudyTimer => {
                self.prefs.show_study_timer = !self.prefs.show_study_timer;
                self.library.save_prefs(&self.prefs);
            }
            PaletteAction::ToggleAmbientTint => {
                self.prefs.ambient_cover_tint = !self.prefs.ambient_cover_tint;
                self.library.save_prefs(&self.prefs);
            }
            PaletteAction::SetThemeMode(m) => self.set_theme_mode(ctx, m),
            PaletteAction::SetPalettePreset(pr) => self.set_palette_preset(ctx, pr),
            PaletteAction::SetMicaBackdrop(m) => self.set_mica_backdrop(ctx, m),
            PaletteAction::SelectTool(t) => self.set_tool_with_toast(t, None),
            PaletteAction::OpenSignaturePad => self.signature_pad.open = true,
            PaletteAction::ApplyPendingRedactions => self.apply_pending_redactions_active_tab(),
            PaletteAction::StripMetadata => self.strip_metadata_active_tab(),
            PaletteAction::ExportAnnotatedPages => self.export_annotated_pages_active_tab(),
            PaletteAction::FlattenAnnotations => self.flatten_annotations_active_tab(),
            PaletteAction::ExportNotesMarkdown => self.export_notes_markdown(),
            PaletteAction::RunOcrPage => self.trigger_manual_ocr_current_page(),
            PaletteAction::PrintDocument => self.print_active_tab(),
            PaletteAction::OpenDiagnostics => self.diagnostics_open = true,
            PaletteAction::OpenShortcutsEditor => self.shortcuts_editor_open = true,
            PaletteAction::CheckUpdates => {
                self.status_msg = "Checking GitHub Releases for Rust Pdf updates...".into();
                self.update_worker.check_now();
            }
            PaletteAction::OpenFileDialog => self.open_pdf_dialog(),
            PaletteAction::GoHome => {
                self.on_home = true;
                self.zen_mode = false;
                self.persist_session_now();
            }
        }
    }

    /// Renders Acrylic CommandBar Dropdown Flyouts (Zoom / Highlighter / Underline / Pen+XP-Pen / Shapes / Text / Theme / More).
    fn draw_toolbar_flyout(&mut self, ctx: &egui::Context, p: &FluentPalette) {
        let Some((kind, anchor)) = self.open_flyout else {
            return;
        };
        let screen = ctx.screen_rect();
        let pos = Pos2::new(
            anchor.x.min(screen.right() - 295.0).max(10.0),
            anchor.y.max(76.0),
        );

        let mut close = false;
        let mut set_mode: Option<ThemeMode> = None;
        let mut set_preset: Option<PalettePreset> = None;
        let mut set_backdrop: Option<MicaBackdrop> = None;
        let mut do_welcome = false;
        let mut toggle_touch = false;
        let mut do_reload_live = false;
        let mut do_save_as = false;
        let mut do_ocr_now = false;
        let mut do_open_cmd = false;
        let mut do_open_diag = false;
        let mut do_open_sigs = false;
        let mut do_check_updates = false;
        let mut do_export_annotated = false;
        let mut do_flatten = false;
        let mut do_strip_meta = false;
        let mut save_prefs_now = false;
        let mut dummy_events: Vec<ReaderEvent> = Vec::new();

        let area_resp = Area::new(Id::new("win11_commandbar_flyout"))
            .fixed_pos(pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                fluent_acrylic_frame(p, 10, 12, 10).show(ui, |ui| match kind {
                    ToolbarFlyout::Zoom => {
                        ui.set_width(180.0);
                        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                            if ui.button("Fit to width").clicked() {
                                tab.fit_mode = ZoomFitMode::FitWidth;
                                close = true;
                            }
                            if ui.button("Fit to page").clicked() {
                                tab.fit_mode = ZoomFitMode::FitPage;
                                tab.zoom_percent = 85;
                                close = true;
                            }
                            ui.separator();
                            for pct in [50u32, 75, 100, 125, 150, 200] {
                                if ui.button(format!("{pct}%")).clicked() {
                                    tab.zoom_percent = pct;
                                    tab.fit_mode = ZoomFitMode::Custom;
                                    close = true;
                                }
                            }
                        }
                    }
                    ToolbarFlyout::Highlight => {
                        ui.set_width(274.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Highlighter options").strong().size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let is_hl2 = self.active_tool == Tool::Highlight2;
                        let preset = if is_hl2 { &mut self.prefs.hl2 } else { &mut self.prefs.hl1 };
                        ui.horizontal(|ui| {
                            if ui.selectable_label(preset.mode == HighlighterMode::TextSnap, "Text-Snap (Locked)").clicked() {
                                preset.mode = HighlighterMode::TextSnap;
                                save_prefs_now = true;
                            }
                            if ui.selectable_label(preset.mode == HighlighterMode::Freehand, "Freehand").clicked() {
                                preset.mode = HighlighterMode::Freehand;
                                save_prefs_now = true;
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("Color palette (includes Red, Green & Black)").size(11.5).color(p.text_secondary));
                        draw_color_swatch_grid(ui, &Rgba::HIGHLIGHT_PALETTE, &mut preset.color, true, p, &mut dummy_events);
                        if !dummy_events.is_empty() {
                            self.active_tool = if is_hl2 { Tool::Highlight2 } else { Tool::Highlight1 };
                            save_prefs_now = true;
                        }
                        if preset.mode == HighlighterMode::Freehand {
                            ui.add_space(6.0);
                            if ui.add(egui::Slider::new(&mut preset.thickness, 8.0..=36.0).text("Width")).changed() {
                                save_prefs_now = true;
                            }
                        }
                    }
                    ToolbarFlyout::Underline => {
                        ui.set_width(274.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Underline options").strong().size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.selectable_label(self.prefs.ul1.mode == HighlighterMode::TextSnap, "Text-Snap (Locked)").clicked() {
                                self.prefs.ul1.mode = HighlighterMode::TextSnap;
                                self.active_tool = Tool::Underline1;
                                save_prefs_now = true;
                            }
                            if ui.selectable_label(self.prefs.ul1.mode == HighlighterMode::Freehand, "Freehand").clicked() {
                                self.prefs.ul1.mode = HighlighterMode::Freehand;
                                self.active_tool = Tool::Underline1;
                                save_prefs_now = true;
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new("Underline color").size(11.5).color(p.text_secondary));
                        draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut self.prefs.ul1.color, false, p, &mut dummy_events);
                        if !dummy_events.is_empty() {
                            self.active_tool = Tool::Underline1;
                            save_prefs_now = true;
                        }
                        ui.add_space(6.0);
                        if ui.add(egui::Slider::new(&mut self.prefs.ul1.thickness, 1.0..=6.0).text("Thickness")).changed() {
                            save_prefs_now = true;
                        }
                    }
                    ToolbarFlyout::Pen => {
                        ui.set_width(284.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Pen & XP-Pen Stylus").strong().size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let is_pen2 = self.active_tool == Tool::Pen2;
                        let preset = if is_pen2 { &mut self.prefs.pen2 } else { &mut self.prefs.pen1 };
                        ui.label(RichText::new("Ink color").size(11.5).color(p.text_secondary));
                        draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut preset.color, false, p, &mut dummy_events);
                        if !dummy_events.is_empty() {
                            self.active_tool = if is_pen2 { Tool::Pen2 } else { Tool::Pen1 };
                            save_prefs_now = true;
                        }
                        ui.add_space(6.0);
                        if ui.add(egui::Slider::new(&mut preset.thickness, 1.0..=16.0).text("Thickness")).changed() {
                            save_prefs_now = true;
                        }
                        ui.separator();
                        let pen_live = pen_snapshot();
                        let hw_status = if pen_live.pen_seen_ever {
                            format!("XP-Pen / Windows Ink active ({}% pressure)", (pen_live.pressure * 100.0) as u32)
                        } else {
                            "XP-Pen / Windows Ink ready (press Q for Radial Wheel)".to_string()
                        };
                        ui.label(RichText::new(hw_status).size(11.0).color(p.accent));
                        ui.add_space(4.0);
                        if ui.add(egui::Slider::new(&mut self.prefs.stylus.pressure_curve, 0.45..=1.9).text("Pressure feel")).changed() {
                            save_prefs_now = true;
                        }
                        if ui.add(egui::Slider::new(&mut self.prefs.stylus.stabilizer_strength, 0.0..=1.0).text("Stabilizer")).changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.stylus.pressure_sensitivity, "Pressure-sensitive variable ink").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.stylus.stylus_auto_ink, "Auto-draw with stylus (fingers scroll)").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.stylus.barrel_opens_radial, "Barrel button opens Radial Quick-Wheel").changed() {
                            save_prefs_now = true;
                        }
                        if !self.prefs.stylus.barrel_opens_radial
                            && ui.checkbox(&mut self.prefs.stylus.barrel_button_erases, "Barrel button / tail flips to Eraser").changed()
                        {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.stylus.palm_rejection, "Hardware palm rejection").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.stylus.hover_cursor, "Show live stylus nib ring").changed() {
                            save_prefs_now = true;
                        }
                    }
                    ToolbarFlyout::Shapes => {
                        ui.set_width(274.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Rich Shapes").strong().size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for (glyph, lbl, tool) in [
                                (icons::SQUARE, "Rect", Tool::Rectangle),
                                (icons::CIRCLE, "Circle", Tool::Ellipse),
                                (icons::ARROW_RIGHT, "Arrow", Tool::Arrow),
                            ] {
                                let sel = self.active_tool == tool;
                                if ui
                                    .add(
                                        egui::Button::new(format!("{glyph} {lbl}"))
                                            .fill(if sel { p.accent } else { p.control_bg })
                                            .min_size(Vec2::new(82.0, 30.0)),
                                    )
                                    .clicked()
                                {
                                    self.active_tool = tool;
                                    self.last_shape_tool = tool;
                                    close = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut self.prefs.shape_color, false, p, &mut dummy_events);
                        if !dummy_events.is_empty() {
                            save_prefs_now = true;
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut self.prefs.shape_dashed, "Dashed").changed() {
                                save_prefs_now = true;
                            }
                            let mut fill_on = self.prefs.shape_fill.is_some();
                            if ui.checkbox(&mut fill_on, "Soft Fill").changed() {
                                self.prefs.shape_fill = if fill_on {
                                    Some(self.prefs.shape_color.with_alpha(55))
                                } else {
                                    None
                                };
                                save_prefs_now = true;
                            }
                        });
                        if ui.add(egui::Slider::new(&mut self.prefs.shape_width, 1.0..=8.0).text("Border")).changed() {
                            save_prefs_now = true;
                        }
                        if ui.add(egui::Slider::new(&mut self.prefs.shape_opacity, 0.25..=1.0).text("Opacity")).changed() {
                            save_prefs_now = true;
                        }
                    }
                    ToolbarFlyout::Text => {
                        ui.set_width(256.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Write on PDF Style").strong().size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            for ff in [TextFontFamily::Sans, TextFontFamily::Serif, TextFontFamily::Mono] {
                                if ui.selectable_label(self.prefs.text_font == ff, ff.label()).clicked() {
                                    self.prefs.text_font = ff;
                                    save_prefs_now = true;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut self.prefs.text_bold, "Bold").changed() {
                                save_prefs_now = true;
                            }
                            if ui.checkbox(&mut self.prefs.text_italic, "Italic").changed() {
                                save_prefs_now = true;
                            }
                            let mut has_bg = self.prefs.text_bg.is_some();
                            if ui.checkbox(&mut has_bg, "Card bg").changed() {
                                self.prefs.text_bg = if has_bg {
                                    Some(Rgba::new(255, 251, 224, 225))
                                } else {
                                    None
                                };
                                save_prefs_now = true;
                            }
                        });
                        ui.add_space(6.0);
                        draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut self.write_text_color, false, p, &mut dummy_events);
                        ui.add_space(6.0);
                        ui.add(egui::Slider::new(&mut self.write_text_size, 10.0..=48.0).text("Font size"));
                    }
                    ToolbarFlyout::Theme => {
                        ui.set_width(276.0);
                        ui.label(RichText::new("Reading Appearance & GPU Shaders").strong().size(13.0));
                        ui.add_space(6.0);
                        for mode in [ThemeMode::Auto, ThemeMode::Light, ThemeMode::Sepia, ThemeMode::Dark] {
                            let sel = self.prefs.theme_mode == mode;
                            if ui.selectable_label(sel, mode.label()).clicked() {
                                set_mode = Some(mode);
                            }
                        }
                        if self.prefs.theme == AppTheme::Sepia {
                            ui.add_space(5.0);
                            if ui.add(egui::Slider::new(&mut self.prefs.sepia_warmth, 0.2..=1.0).text("Warmth")).changed() {
                                save_prefs_now = true;
                            }
                        }
                        if self.prefs.theme == AppTheme::Dark {
                            ui.add_space(4.0);
                            if ui.checkbox(&mut self.prefs.invert_pages_in_dark, "GPU hue-preserving dark pages").changed() {
                                save_prefs_now = true;
                            }
                        }
                        ui.separator();
                        ui.label(RichText::new("Fluent Palette Preset").size(11.5).strong().color(p.text_secondary));
                        for pr in PalettePreset::ALL {
                            if ui.selectable_label(self.prefs.palette_preset == pr, pr.label()).clicked() {
                                set_preset = Some(pr);
                            }
                        }
                        ui.separator();
                        ui.label(RichText::new("Windows 11 Window Material").size(11.5).strong().color(p.text_secondary));
                        ui.horizontal_wrapped(|ui| {
                            for mat in MicaBackdrop::ALL {
                                if ui.selectable_label(self.prefs.mica_backdrop == mat, mat.label()).clicked() {
                                    set_backdrop = Some(mat);
                                }
                            }
                        });
                        ui.separator();
                        if ui.checkbox(&mut self.prefs.reading_ruler, "Reading Ruler / Focus Band").changed() {
                            save_prefs_now = true;
                        }
                        if self.prefs.reading_ruler {
                            if ui.add(egui::Slider::new(&mut self.prefs.reading_ruler_height, 24.0..=110.0).text("Band")).changed() {
                                save_prefs_now = true;
                            }
                            if ui.add(egui::Slider::new(&mut self.prefs.reading_ruler_dim, 0.12..=0.68).text("Dim")).changed() {
                                save_prefs_now = true;
                            }
                        }
                        if ui.checkbox(&mut self.prefs.ambient_cover_tint, "Subtle book-cover canvas tint").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.smooth_animations, "Smooth spring zoom animations").changed() {
                            save_prefs_now = true;
                        }
                    }
                    ToolbarFlyout::More => {
                        ui.set_width(278.0);
                        if ui.button(format!("{}  Spotlight Command Palette (Ctrl+K)", icons::COMMAND)).clicked() {
                            do_open_cmd = true;
                            close = true;
                        }
                        if !self.on_home && self.active_tab < self.tabs.len() {
                            if ui.button(format!("{}  Zen Distraction-Free Mode (F10)", icons::FULLSCREEN)).clicked() {
                                self.zen_mode = !self.zen_mode;
                                close = true;
                            }
                            ui.separator();
                            if ui.button("Save As... (Ctrl+Shift+S)").clicked() {
                                do_save_as = true;
                                close = true;
                            }
                            if ui.button("Recognize Text (Run OCR on page)").clicked() {
                                do_ocr_now = true;
                                close = true;
                            }
                            if ui.button("Reload live file from disk (F5)").clicked() {
                                do_reload_live = true;
                                close = true;
                            }
                            if ui.button(format!("{}  Handwritten / Image Signatures...", icons::SIGNATURE)).clicked() {
                                do_open_sigs = true;
                                close = true;
                            }
                            if ui.button(format!("{}  Permanent Redaction Tool", icons::REDACT)).clicked() {
                                self.set_tool_with_toast(Tool::Redact, None);
                                close = true;
                            }
                            if ui.button(format!("{}  Add Callout Box (with Arrow)", icons::CALLOUT)).clicked() {
                                self.set_tool_with_toast(Tool::Callout, None);
                                close = true;
                            }
                            if ui.button(format!("{}  Add Collapsible Sticky Note", icons::NOTE)).clicked() {
                                self.set_tool_with_toast(Tool::StickyNote, None);
                                close = true;
                            }
                            ui.separator();
                            if ui.button("Export Annotated/Bookmarked Pages...").clicked() {
                                do_export_annotated = true;
                                close = true;
                            }
                            if ui.button("Flatten Annotations into Copy...").clicked() {
                                do_flatten = true;
                                close = true;
                            }
                            if ui.button("Strip All PDF Metadata...").clicked() {
                                do_strip_meta = true;
                                close = true;
                            }
                            ui.separator();
                        }
                        if ui.checkbox(&mut self.prefs.hide_all_annotations, "Hide all annotations (Ctrl+Shift+H)").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.show_progress_bar, "Reading progress bar").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.show_study_timer, "Study / Pomodoro timer").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.battery_saver_throttle, "Battery Saver auto-throttle").changed() {
                            save_prefs_now = true;
                        }
                        if ui.checkbox(&mut self.prefs.auto_check_updates, "Auto-check GitHub updates").changed() {
                            save_prefs_now = true;
                        }
                        if ui.button("Customize 1–9 Floating Shortcuts...").clicked() {
                            self.shortcuts_editor_open = true;
                            close = true;
                        }
                        if ui.button("Customize context menu...").clicked() {
                            self.ctx_menu.editor_open = true;
                            close = true;
                        }
                        if ui.button(format!("{}  System Diagnostics & VRAM Health...", icons::DIAGNOSTICS)).clicked() {
                            do_open_diag = true;
                            close = true;
                        }
                        if ui.button(format!("{}  Check for Updates (SHA-256)...", icons::UPDATE)).clicked() {
                            do_check_updates = true;
                            close = true;
                        }
                        if ui
                            .button(if self.prefs.touch_mode {
                                "Switch to Desktop Mode"
                            } else {
                                "Enable Touchscreen Mode"
                            })
                            .clicked()
                        {
                            toggle_touch = true;
                            close = true;
                        }
                        if ui.button("Open Built-in Welcome Guide").clicked() {
                            do_welcome = true;
                            close = true;
                        }
                    }
                });
            });

        // Click outside dismiss for flyout
        if ctx.input(|i| i.pointer.primary_pressed()) {
            if let Some(pt) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.contains(pt) && pt.y > 82.0 {
                    close = true;
                }
            }
        }

        if save_prefs_now {
            self.library.save_prefs(&self.prefs);
        }
        if close {
            self.open_flyout = None;
        }
        if let Some(m) = set_mode {
            self.set_theme_mode(ctx, m);
        }
        if let Some(pr) = set_preset {
            self.set_palette_preset(ctx, pr);
        }
        if let Some(mat) = set_backdrop {
            self.set_mica_backdrop(ctx, mat);
        }
        if do_open_cmd {
            self.command_palette.open = true;
            self.command_palette.query.clear();
            self.command_palette.focus_input = true;
        }
        if do_open_diag {
            self.diagnostics_open = true;
        }
        if do_open_sigs {
            self.signature_pad.open = true;
        }
        if do_check_updates {
            self.status_msg = "Checking GitHub Releases for updates...".into();
            self.update_worker.check_now();
        }
        if do_export_annotated {
            self.export_annotated_pages_active_tab();
        }
        if do_flatten {
            self.flatten_annotations_active_tab();
        }
        if do_strip_meta {
            self.strip_metadata_active_tab();
        }
        if do_welcome {
            self.open_welcome_guide();
        }
        if toggle_touch {
            self.toggle_touch_mode(ctx);
        }
        if do_reload_live {
            self.reload_active_live_file();
        }
        if do_save_as {
            self.save_active_tab(true);
        }
        if do_ocr_now {
            self.trigger_manual_ocr_current_page();
        }
    }
}

/// Renders one page card inside Single-Page, Two-Page Spread, or Split-Screen Compare viewport!
/// Uses DirectX/wgpu WGSL GPU shader (#2, #8), High-Zoom Tiled Rendering (#3), Soft Elevation
/// Shadows (#22), AcroForm Fields (#13), and Collapsible Sticky Notes (#16).
/// Returns `(is_center, page_rect)`.
#[allow(clippy::too_many_arguments)]
fn render_one_page_widget(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    tab: &mut TabDoc,
    page_idx: usize,
    scale: f32,
    ppp: f32,
    tint_mode: PageTintMode,
    trim_margins: bool,
    active_tool: Tool,
    prefs: &AppPrefs,
    p: &FluentPalette,
    gpu_renderer: Option<&SharedGpuRenderer>,
    frame_gpu_slot: &mut u64,
    worker: &PdfWorker,
    read_aloud_state: &ReadAloudState,
    active_drag: &mut ActiveDrag,
    long_press: &mut LongPressTracker,
    ctx_menu: &mut ContextMenuState,
    radial_wheel: &mut RadialWheelState,
    queued_renders: &mut usize,
    interactive: bool,
    scroll_target: Option<usize>,
    reader_events: &mut Vec<ReaderEvent>,
) -> (bool, Rect) {
    let (pw, ph) = tab.page_sizes[page_idx];
    let (disp_w, disp_h) = if tab.rotation_deg % 180 == 90 {
        (ph, pw)
    } else {
        (pw, ph)
    };

    let crop_uv = if trim_margins {
        tab.page_crops.get(&page_idx).copied().unwrap_or([0.0, 0.0, 1.0, 1.0])
    } else {
        [0.0, 0.0, 1.0, 1.0]
    };
    let u0 = crop_uv[0];
    let v0 = crop_uv[1];
    let u1 = crop_uv[2];
    let v1 = crop_uv[3];
    let display_size = Vec2::new(disp_w * (u1 - u0) * scale, disp_h * (v1 - v0) * scale);
    let (rect, resp) = ui.allocate_exact_size(display_size, Sense::click_and_drag());

    if scroll_target == Some(page_idx) {
        ui.scroll_to_rect(rect, Some(egui::Align::TOP));
    }

    if !ui.is_rect_visible(rect) {
        return (false, rect);
    }

    let is_center = {
        let clip_center_y = ui.clip_rect().center().y;
        rect.top() <= clip_center_y && rect.bottom() >= clip_center_y
    };

    let want_chars = !tab.page_chars.contains_key(&page_idx)
        && !tab.in_flight_chars.contains(&page_idx)
        && !tab.ocr_in_flight.contains(&page_idx);
    let want_links = !tab.page_links.contains_key(&page_idx) && !tab.in_flight_links.contains(&page_idx);
    let want_forms = !tab.page_forms.contains_key(&page_idx) && !tab.in_flight_forms.contains(&page_idx);
    let want_crop = !tab.page_crops.contains_key(&page_idx);

    let painter = ui.painter_at(rect.expand(14.0));
    // Soft multi-layer Windows 11 Fluent ambient elevation shadow (#22)!
    paint_page_elevation_shadow(&painter, rect, p.is_dark);

    let paper_bg = match tint_mode {
        PageTintMode::DarkInverted => Color32::from_rgb(28, 28, 30),
        PageTintMode::Sepia { .. } => Color32::from_rgb(246, 237, 217),
        PageTintMode::Light => Color32::WHITE,
    };
    painter.rect_filled(rect, CornerRadius::same(3), paper_bg);

    let hidden_native: Vec<usize> = tab
        .annotations
        .iter()
        .filter(|a| a.page_index == page_idx && a.is_deleted)
        .filter_map(|a| a.native_annot_index)
        .collect();
    let mult_hls: Vec<MultiplyHighlight> = if prefs.hide_all_annotations {
        Vec::new()
    } else {
        tab.annotations
            .iter()
            .filter(|a| a.page_index == page_idx && !a.is_deleted)
            .filter_map(|a| match &a.kind {
                AnnotationKind::Highlight { quads, color, .. } => Some(MultiplyHighlight {
                    quads: quads.clone(),
                    freehand_points: Vec::new(),
                    freehand_width: 0.0,
                    color: *color,
                }),
                AnnotationKind::FreehandHighlight { points, color, width } => Some(MultiplyHighlight {
                    quads: Vec::new(),
                    freehand_points: points.clone(),
                    freehand_width: *width,
                    color: *color,
                }),
                _ => None,
            })
            .collect()
    };

    let desired_full_px = (disp_w * scale * ppp).clamp(180.0, 6400.0) as u32;
    let use_tiling = gpu_renderer.is_some() && desired_full_px > 2100;
    // Cap full-page base bitmap at 2048px when tiling kicks in so VRAM stays tiny (#3)!
    let base_px = desired_full_px.min(if use_tiling { 1600 } else { 2200 });
    let width_bucket = ((base_px + 63) / 64) * 64;
    let render_gen = worker.current_render_generation();

    let bitmap_has_baked_highlights;

    if let Some(gpu_arc) = gpu_renderer {
        // GPU SHADER PATH (#2, #3, #8):
        // Base page is ALWAYS rendered clean Light ONCE (reused at 120 FPS across Light / Sepia / Dark!).
        let base_key = PageRenderKey {
            page_index: page_idx,
            width_bucket,
            rotation: tab.rotation_deg,
            tint_mode: PageTintMode::Light,
            annot_rev: if hidden_native.is_empty() { 0 } else { tab.annot_rev },
        };
        let gpu_base_key = GpuTexKey {
            tab_id: tab.tab_id,
            page_index: page_idx,
            width_bucket,
            rotation: tab.rotation_deg,
            tile: None,
            annot_rev: base_key.annot_rev,
        };
        let gpu_hl_key = if !mult_hls.is_empty() {
            Some(GpuHlKey {
                tab_id: tab.tab_id,
                page_index: page_idx,
                rotation: tab.rotation_deg,
                annot_rev: tab.annot_rev,
            })
        } else {
            None
        };

        let (has_base, fallback_key, has_hl) = gpu_arc
            .lock()
            .map(|g| {
                let hb = g.has_page(&gpu_base_key);
                let fb = if hb {
                    None
                } else {
                    g.find_fallback_key(tab.tab_id, page_idx, tab.rotation_deg)
                };
                let hhl = gpu_hl_key.as_ref().is_some_and(|hk| g.has_highlight(hk));
                (hb, fb, hhl)
            })
            .unwrap_or((false, None, false));

        if !has_base && !tab.in_flight_renders.contains(&base_key) && *queued_renders < 4 {
            tab.in_flight_renders.insert(base_key.clone());
            if want_chars {
                tab.in_flight_chars.insert(page_idx);
            }
            if want_links {
                tab.in_flight_links.insert(page_idx);
            }
            if want_forms {
                tab.in_flight_forms.insert(page_idx);
            }
            worker.send(WorkerCmd::RenderPage {
                tab_id: tab.tab_id,
                key: base_key,
                gen: render_gen,
                hidden_native_annots: hidden_native.clone(),
                multiply_highlights: Vec::new(), // Highlights handled by GPU SDF shader!
                want_chars,
                want_links,
                want_forms,
                want_crop,
                is_prefetch: false,
            });
            *queued_renders += 1;
        } else if want_chars {
            tab.in_flight_chars.insert(page_idx);
            worker.send(WorkerCmd::ExtractChars {
                tab_id: tab.tab_id,
                page_index: page_idx,
            });
        }

        // Request pure SDF highlight mask when highlights exist on this page (#8)
        if !mult_hls.is_empty()
            && !has_hl
            && !tab.in_flight_hl_masks.contains(&(page_idx, tab.annot_rev))
        {
            let mask_w = width_bucket.clamp(480, 1280) as usize;
            let mask_h = ((mask_w as f32) * (disp_h / disp_w.max(1.0))).round().max(1.0) as usize;
            tab.in_flight_hl_masks.insert((page_idx, tab.annot_rev));
            worker.send(WorkerCmd::BuildHighlightMask {
                tab_id: tab.tab_id,
                page_index: page_idx,
                rotation: tab.rotation_deg,
                annot_rev: tab.annot_rev,
                page_w: pw,
                page_h: ph,
                width: mask_w,
                height: mask_h,
                highlights: mult_hls,
            });
        }
        bitmap_has_baked_highlights = has_hl;

        // Draw base page (or progressive low-res fallback while crisp tiles stream in #9!)
        let active_draw_key = if has_base {
            Some(gpu_base_key)
        } else {
            fallback_key
        };
        if let Some(dk) = active_draw_key {
            *frame_gpu_slot += 1;
            paint_gpu_pdf_rect(
                &painter,
                rect,
                [u0, v0, u1, v1],
                *frame_gpu_slot,
                dk,
                if has_hl { gpu_hl_key.clone() } else { None },
                tint_mode,
            );
        }

        // High-Zoom Tiled Viewport Rendering (#3): crisp tiles ONLY for visible screen area (>180% zoom)!
        if use_tiling {
            let grid: u16 = if desired_full_px > 3600 { 3 } else { 2 };
            let tile_full_w = ((desired_full_px + 127) / 128) * 128;
            let clip_r = ui.clip_rect();
            let full_w_screen = disp_w * scale;
            let full_h_screen = disp_h * scale;
            let full_left = rect.left() - u0 * full_w_screen;
            let full_top = rect.top() - v0 * full_h_screen;

            for row in 0..grid {
                for col in 0..grid {
                    let t_left = full_left + (col as f32 / grid as f32) * full_w_screen;
                    let t_right = full_left + ((col + 1) as f32 / grid as f32) * full_w_screen;
                    let t_top = full_top + (row as f32 / grid as f32) * full_h_screen;
                    let t_bot = full_top + ((row + 1) as f32 / grid as f32) * full_h_screen;
                    let tile_screen = Rect::from_min_max(Pos2::new(t_left, t_top), Pos2::new(t_right, t_bot));
                    let vis_tile = tile_screen.intersect(rect).intersect(clip_r);
                    if vis_tile.width() < 2.0 || vis_tile.height() < 2.0 {
                        continue;
                    }
                    let tkey = TileRenderKey {
                        page_index: page_idx,
                        full_width_px: tile_full_w,
                        rotation: tab.rotation_deg,
                        tile: (col, row, grid, grid),
                        annot_rev: if hidden_native.is_empty() { 0 } else { tab.annot_rev },
                    };
                    let gpu_tkey = GpuTexKey {
                        tab_id: tab.tab_id,
                        page_index: page_idx,
                        width_bucket: tile_full_w,
                        rotation: tab.rotation_deg,
                        tile: Some((col, row, grid, grid)),
                        annot_rev: tkey.annot_rev,
                    };
                    let has_tile = gpu_arc.lock().map(|g| g.has_page(&gpu_tkey)).unwrap_or(false);
                    if has_tile {
                        *frame_gpu_slot += 1;
                        paint_gpu_pdf_rect(
                            &painter.with_clip_rect(rect),
                            tile_screen,
                            [0.0, 0.0, 1.0, 1.0],
                            *frame_gpu_slot,
                            gpu_tkey,
                            None, // Base pass already draws highlights; for crisp high-zoom tiles, keep clean!
                            tint_mode,
                        );
                    } else if !tab.in_flight_tiles.contains(&tkey) && *queued_renders < 6 {
                        tab.in_flight_tiles.insert(tkey.clone());
                        worker.send(WorkerCmd::RenderTile {
                            tab_id: tab.tab_id,
                            key: tkey,
                            gen: render_gen,
                            hidden_native_annots: hidden_native.clone(),
                        });
                        *queued_renders += 1;
                    }
                }
            }
        }
    } else {
        // Software fallback path (headless / non-wgpu)
        let key = PageRenderKey {
            page_index: page_idx,
            width_bucket,
            rotation: tab.rotation_deg,
            tint_mode,
            annot_rev: tab.annot_rev,
        };
        if !tab.page_textures.contains(&key)
            && !tab.in_flight_renders.contains(&key)
            && *queued_renders < 4
        {
            tab.in_flight_renders.insert(key.clone());
            if want_chars {
                tab.in_flight_chars.insert(page_idx);
            }
            if want_links {
                tab.in_flight_links.insert(page_idx);
            }
            if want_forms {
                tab.in_flight_forms.insert(page_idx);
            }
            worker.send(WorkerCmd::RenderPage {
                tab_id: tab.tab_id,
                key: key.clone(),
                gen: render_gen,
                hidden_native_annots: hidden_native,
                multiply_highlights: mult_hls,
                want_chars,
                want_links,
                want_forms,
                want_crop,
                is_prefetch: false,
            });
            *queued_renders += 1;
        }
        bitmap_has_baked_highlights = tab.page_textures.contains(&key);
        if let Some(tex) = tab
            .page_textures
            .get(&key)
            .or_else(|| tab.fallback_textures.get(&page_idx))
        {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1)),
                Color32::WHITE,
            );
        }
    }

    // Virtual full-page origin accounts cleanly for margin crop offset
    let full_origin = Pos2::new(
        rect.left() - u0 * disp_w * scale,
        rect.top() - v0 * disp_h * scale,
    );

    let ra_rects = if read_aloud_state.active && read_aloud_state.tab_id == tab.tab_id {
        read_aloud_state
            .segments
            .get(read_aloud_state.cursor)
            .filter(|s| s.page_index == page_idx)
            .map(|s| s.rects.as_slice())
    } else {
        None
    };

    let chars_slice = tab.page_chars.get(&page_idx).map(|v| v.as_slice());
    let links_slice: &[PageLink] = tab.page_links.get(&page_idx).map(|v| v.as_slice()).unwrap_or(&[]);
    let page_painter = painter.with_clip_rect(rect);

    paint_page_annotations(
        ctx,
        &page_painter,
        full_origin,
        scale,
        pw,
        ph,
        tab.rotation_deg,
        page_idx,
        &tab.annotations,
        chars_slice,
        links_slice,
        if interactive { tab.selected_annot_id } else { None },
        if interactive { tab.editing_freetext_id } else { None },
        &tab.search_hits,
        tab.search_cursor,
        if interactive { tab.text_selection.as_ref() } else { None },
        ra_rects,
        if interactive { active_drag } else { &ActiveDrag::None },
        if interactive { active_tool } else { Tool::Select },
        prefs,
        bitmap_has_baked_highlights,
        &mut tab.image_textures,
    );

    if interactive {
        // Interactive AcroForm Fields Overlay (#13)
        if active_tool == Tool::Select {
            if let Some(fields) = tab.page_forms.get_mut(&page_idx) {
                if !fields.is_empty() {
                    draw_page_form_fields(
                        ctx,
                        full_origin,
                        scale,
                        pw,
                        ph,
                        tab.rotation_deg,
                        page_idx,
                        fields,
                        &mut tab.dirty,
                        p,
                        reader_events,
                    );
                }
            }
        }

        // Collapsible Inline-Editable Sticky Notes (#16)
        if !prefs.hide_all_annotations {
            draw_expanded_sticky_notes(
                ctx,
                full_origin,
                scale,
                pw,
                ph,
                tab.rotation_deg,
                page_idx,
                &mut tab.annotations,
                &mut tab.dirty,
                p,
                reader_events,
            );
        }

        if let Some(sel) = &tab.text_selection {
            if sel.page == page_idx {
                draw_text_selection_pill(
                    ctx,
                    full_origin,
                    scale,
                    pw,
                    ph,
                    tab.rotation_deg,
                    sel,
                    p,
                    reader_events,
                );
            }
        }

        handle_page_pointer(
            ctx,
            &resp,
            full_origin,
            scale,
            pw,
            ph,
            tab.rotation_deg,
            page_idx,
            active_tool,
            prefs,
            &tab.annotations,
            chars_slice,
            links_slice,
            tab.selected_annot_id,
            active_drag,
            long_press,
            ctx_menu,
            radial_wheel,
            &mut tab.next_annot_id,
            reader_events,
        );

        if let Some(eid) = tab.editing_freetext_id {
            if let Some(a) = tab
                .annotations
                .iter_mut()
                .find(|a| a.id == eid && a.page_index == page_idx && !a.is_deleted)
            {
                draw_inline_freetext_editor(
                    ctx,
                    full_origin,
                    scale,
                    pw,
                    ph,
                    tab.rotation_deg,
                    a,
                    &mut tab.freetext_just_created,
                    &mut tab.dirty,
                    p,
                    prefs.touch_mode,
                    reader_events,
                );
            }
        }
    }

    (is_center, rect)
}

impl eframe::App for PdfReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(ref gpu) = self.gpu_renderer {
            if let Ok(mut g) = gpu.lock() {
                g.clear_frame_slots();
            }
        }
        let mut frame_gpu_slot: u64 = 0;

        self.poll_worker_replies(ctx);
        self.poll_ocr_and_tts();
        self.poll_live_file_changes();
        self.poll_auto_system_theme(ctx);
        self.poll_power_and_ipc();
        self.poll_recovery_and_session();
        if self.study_timer.tick(ctx) {
            self.status_msg = "Study timer complete! Take a short break.".into();
        }

        // Step silky spring-physics zoom on active tab (#23), requesting repaint ONLY while animating (#10 0% idle CPU!)
        let dt = ctx.input(|i| i.unstable_dt).clamp(0.004, 0.05);
        let anim_on = self.prefs.smooth_animations && self.os_animations;
        if !self.on_home && self.active_tab < self.tabs.len() {
            let tab = &mut self.tabs[self.active_tab];
            if tab.zoom_spring.step(dt, 18.0, anim_on) {
                ctx.request_repaint();
            }
        }

        self.handle_global_shortcuts_and_pinch(ctx);
        handle_borderless_window_resize(ctx, self.fullscreen || self.zen_mode);

        if !self.on_home && ctx.input(|i| i.key_pressed(Key::F5)) {
            self.reload_active_live_file();
        }

        let p = self.current_palette();
        self.draw_password_modal(ctx, &p);

        // Save-Conflict Modal (#4): protects both user edits and external disk changes!
        if let Some((_cid, cpath)) = self.disk_conflict_modal.clone() {
            let mut choice: Option<u8> = None;
            egui::Window::new("External Disk Change Detected")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "'{}' was modified by another app while you had unsaved annotations.",
                            cpath.file_name().map(|s| s.to_string_lossy()).unwrap_or_default()
                        ))
                        .strong(),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Save As Copy (Safe)").color(p.accent_text))
                                    .fill(p.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            choice = Some(1);
                        }
                        if ui.button("Overwrite Disk File").clicked() {
                            choice = Some(2);
                        }
                        if ui.button("Reload Disk Version").clicked() {
                            choice = Some(3);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(0);
                        }
                    });
                });
            if let Some(c) = choice {
                self.disk_conflict_modal = None;
                match c {
                    1 => self.save_active_tab_force(true),
                    2 => self.save_active_tab_force(false),
                    3 => self.reload_active_live_file(),
                    _ => {}
                }
            }
        }

        if draw_shortcuts_editor_window(ctx, &mut self.shortcuts_editor_open, &mut self.prefs, &p) {
            self.library.save_prefs(&self.prefs);
        }

        // Diagnostics & Health Check Modal (#7)
        if self.diagnostics_open {
            let (gpu_info, vram_used, vram_budget) = self
                .gpu_renderer
                .as_ref()
                .and_then(|g| {
                    g.lock().ok().map(|s| {
                        let (u, b) = s.vram_stats();
                        (s.adapter_summary().to_string(), u, b)
                    })
                })
                .unwrap_or_else(|| ("CPU Software Fallback".into(), 0, self.hw_profile.vram_budget_bytes));
            let (ocr_files, ocr_bytes) = self.ocr_disk_cache.stats();
            let diag_act = draw_diagnostics_window(
                ctx,
                &mut self.diagnostics_open,
                &gpu_info,
                vram_used,
                vram_budget,
                &self.hw_profile.summary(),
                self.power_status,
                ocr_files,
                ocr_bytes,
                &self.ocr_langs,
                pen_snapshot().pen_seen_ever,
                self.tabs.len(),
                &p,
            );
            if let Some(da) = diag_act {
                match da {
                    DiagnosticsAction::ClearOcrCache => {
                        self.ocr_disk_cache.clear_all();
                        self.status_msg = "Cleared persistent OCR disk cache".into();
                    }
                    DiagnosticsAction::OpenLogsFolder => {
                        reveal_in_explorer(&logs_dir());
                    }
                    DiagnosticsAction::CheckUpdatesNow => {
                        self.status_msg = "Checking GitHub Releases for Rust Pdf updates...".into();
                        self.update_worker.check_now();
                    }
                    DiagnosticsAction::CopyReport(txt) => {
                        let _ = copy_text_to_clipboard(&txt);
                        self.status_msg = "Copied diagnostics report to clipboard".into();
                    }
                    DiagnosticsAction::ExportReport(txt) => {
                        if let Some(dest) = rfd::FileDialog::new()
                            .set_title("Export Rust Pdf Diagnostics")
                            .set_file_name("rust-pdf-diagnostics.txt")
                            .add_filter("Text", &["txt"])
                            .save_file()
                        {
                            if std::fs::write(&dest, txt.as_bytes()).is_ok() {
                                self.status_msg = format!("Exported diagnostics to '{}'", dest.display());
                            }
                        }
                    }
                }
            }
        }

        // Reusable Handwritten / Image Signature Pad (#13)
        if let Some(SignatureAction::StampSignature {
            png_bytes,
            width_px,
            height_px,
        }) = draw_signature_pad_window(ctx, &mut self.signature_pad, &mut self.sig_thumbs, &p)
        {
            self.stamp_signature_on_active_page(png_bytes, width_px, height_px);
        }

        // Inline Define / Translate Popover (#17)
        draw_define_popover(ctx, &mut self.define_popover, &p);

        // Verified SHA-256 Auto-Updater Banner (#18)
        if let Some(ua) = draw_update_banner(ctx, &self.update_status, &p) {
            match ua {
                UpdateBannerAction::Download {
                    version,
                    installer_url,
                    sha256_url,
                } => {
                    self.update_worker
                        .download_and_verify(version, installer_url, sha256_url);
                }
                UpdateBannerAction::Install(path) => {
                    match launch_downloaded_installer(&path) {
                        Ok(()) => {
                            self.persist_session_now();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(e) => self.status_msg = e,
                    }
                }
                UpdateBannerAction::Dismiss => {
                    self.update_status = UpdateStatus::Idle;
                }
            }
        }

        // Spotlight Command Palette (`Ctrl+K`) (#30)
        {
            let has_doc_now = !self.on_home && self.active_tab < self.tabs.len();
            let (pg_cnt, bms): (usize, Vec<BookmarkEntry>) = if has_doc_now {
                let t = &self.tabs[self.active_tab];
                (t.page_sizes.len(), t.bookmarks.clone())
            } else {
                (0, Vec::new())
            };
            if let Some(pa) = draw_command_palette(
                ctx,
                &mut self.command_palette,
                has_doc_now,
                pg_cnt,
                &bms,
                self.zen_mode,
                &self.prefs,
                &p,
            ) {
                self.execute_palette_action(ctx, pa);
            }
        }

        // Non-blocking Heavy-Operation Progress Toast + Cancel Button (#5)
        if let Some((ref op_lbl, pct)) = self.active_op_progress.clone() {
            Area::new(Id::new("win11_op_progress_toast"))
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, if self.zen_mode { 14.0 } else { 88.0 }))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(&p, 12, 12, 7).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(op_lbl).size(12.0).color(p.text_primary));
                            ui.add(egui::ProgressBar::new(pct.clamp(0.05, 1.0)).desired_width(96.0));
                            if ui.small_button("Cancel").clicked() {
                                self.worker.cancel_active_op();
                                self.status_msg = "Cancelling operation...".into();
                            }
                        });
                    });
                });
        }

        // OS drag-and-drop PDF files
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .filter(|path| {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("pdf"))
                        .unwrap_or(false)
                })
                .collect()
        });
        for path in dropped {
            self.request_open_pdf(&path, None);
        }

        let has_doc = !self.on_home && self.active_tab < self.tabs.len();
        let touch = self.prefs.touch_mode;
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        let mut close_tab_idx: Option<usize> = None;
        let mut switch_tab_idx: Option<usize> = None;
        let mut tear_off_tab_idx: Option<usize> = None;
        let mut split_pick_idx: Option<usize> = None;
        let mut go_home = false;
        let mut do_open = false;
        let mut do_save = false;
        let mut do_print = false;
        let mut do_paste = false;
        let mut do_undo = false;
        let mut do_redo = false;
        let mut do_search = false;
        let mut do_bookmark = false;
        let mut do_zoom_in = false;
        let mut do_zoom_out = false;
        let mut do_rotate = false;
        let mut do_toggle_sidebar = false;
        let mut do_toggle_spread = false;
        let mut do_toggle_split = false;
        let mut do_toggle_crop = false;
        let mut do_nav_back = false;
        let mut do_nav_fwd = false;
        let mut do_toggle_fullscreen = false;

        // =========================================================================
        // 1. INTEGRATED WINDOWS 11 TITLEBAR + BROWSER TAB STRIP (hidden in Zen Mode #21!)
        // =========================================================================
        if !self.fullscreen && !self.zen_mode {
            egui::TopBottomPanel::top("win11_integrated_titlebar")
                .exact_height(40.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(p.titlebar_strip).inner_margin(Margin::ZERO))
                .show(ctx, |ui| {
                    let bar_rect = ui.max_rect();
                    ui.painter().line_segment(
                        [Pos2::new(bar_rect.left(), bar_rect.bottom() - 0.5), Pos2::new(bar_rect.right(), bar_rect.bottom() - 0.5)],
                        Stroke::new(1.0_f32, p.border_subtle),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        // Far-left crisp transparent Rust PDF Reader icon
                        let (icon_slot, _) = ui.allocate_exact_size(Vec2::new(42.0, 40.0), Sense::hover());
                        ui.painter().image(
                            self.app_logo.id(),
                            Rect::from_center_size(icon_slot.center(), Vec2::splat(22.0)),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );

                        // Open PDF tabs (smooth continuous 8px top corners + right-click Tear Off / Split!)
                        for (i, tab) in self.tabs.iter().enumerate() {
                            let is_active = !self.on_home && i == self.active_tab;
                            let is_split_second = !self.on_home && self.split_tab == Some(i);
                            let tab_w = 200.0_f32.min(((bar_rect.width() - 340.0) / self.tabs.len().max(1) as f32).clamp(112.0, 200.0));
                            let (slot, _) = ui.allocate_exact_size(Vec2::new(tab_w, 40.0), Sense::hover());
                            let tab_rect = Rect::from_min_max(
                                Pos2::new(slot.left() + 2.0, slot.top() + 5.0),
                                Pos2::new(slot.right() - 2.0, slot.bottom()),
                            );
                            let close_rect = Rect::from_center_size(
                                Pos2::new(tab_rect.right() - 16.0, tab_rect.center().y),
                                Vec2::splat(20.0),
                            );
                            let body_resp = ui.interact(tab_rect, ui.id().with(("tab_body", tab.tab_id)), Sense::click());
                            let close_resp = ui.interact(close_rect, ui.id().with(("tab_close", tab.tab_id)), Sense::click());

                            let cr = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
                            if is_active {
                                ui.painter().rect_filled(tab_rect, cr, p.commandbar_bg);
                                ui.painter().rect_stroke(tab_rect, cr, Stroke::new(1.0_f32, p.border_subtle), egui::StrokeKind::Inside);
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        Pos2::new(tab_rect.left() + 1.0, tab_rect.bottom() - 2.0),
                                        Pos2::new(tab_rect.right() - 1.0, tab_rect.bottom() + 1.0),
                                    ),
                                    CornerRadius::ZERO,
                                    p.commandbar_bg,
                                );
                            } else if is_split_second {
                                ui.painter().rect_filled(tab_rect, cr, p.control_hover.gamma_multiply(0.95));
                                ui.painter().rect_stroke(tab_rect, cr, Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                            } else if body_resp.hovered() {
                                ui.painter().rect_filled(tab_rect, cr, p.control_hover.gamma_multiply(0.8));
                            }

                            ui.painter().text(
                                Pos2::new(tab_rect.left() + 13.0, tab_rect.center().y),
                                Align2::LEFT_CENTER,
                                if is_split_second { icons::SPLIT_VIEW } else { icons::PAGE },
                                egui::FontId::new(13.0, egui::FontFamily::Name("FluentIcons".into())),
                                if is_active || is_split_second { p.accent } else { p.text_secondary },
                            );

                            let title_clip = Rect::from_min_max(
                                Pos2::new(tab_rect.left() + 32.0, tab_rect.top()),
                                Pos2::new(close_rect.left() - 4.0, tab_rect.bottom()),
                            );
                            let lbl = if tab.dirty { format!("{} •", tab.title) } else { tab.title.clone() };
                            ui.painter().with_clip_rect(title_clip).text(
                                Pos2::new(title_clip.left(), tab_rect.center().y),
                                Align2::LEFT_CENTER,
                                lbl,
                                egui::FontId::proportional(12.5),
                                if is_active { p.text_primary } else { p.text_secondary },
                            );

                            if close_resp.hovered() {
                                ui.painter().rect_filled(close_rect, CornerRadius::same(4), p.control_hover);
                            }
                            ui.painter().text(
                                close_rect.center(),
                                Align2::CENTER_CENTER,
                                icons::CANCEL,
                                egui::FontId::new(9.5, egui::FontFamily::Name("FluentIcons".into())),
                                p.text_secondary,
                            );

                            body_resp.context_menu(|ui| {
                                if ui.button(format!("{}  Open in new window (Tear off)", icons::OPEN_NEW)).clicked() {
                                    tear_off_tab_idx = Some(i);
                                    ui.close_menu();
                                }
                                if self.tabs.len() >= 2 && i != self.active_tab {
                                    if ui.button(format!("{}  Compare in Split Screen", icons::SPLIT_VIEW)).clicked() {
                                        split_pick_idx = Some(i);
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button("Close tab (Ctrl+W)").clicked() {
                                    close_tab_idx = Some(i);
                                    ui.close_menu();
                                }
                            });

                            if close_resp.clicked() {
                                close_tab_idx = Some(i);
                            } else if body_resp.clicked() {
                                switch_tab_idx = Some(i);
                            }
                        }

                        // Home tab
                        if self.on_home || self.tabs.is_empty() {
                            let (slot, _) = ui.allocate_exact_size(Vec2::new(136.0, 40.0), Sense::hover());
                            let tab_rect = Rect::from_min_max(
                                Pos2::new(slot.left() + 2.0, slot.top() + 5.0),
                                Pos2::new(slot.right() - 2.0, slot.bottom()),
                            );
                            let cr = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
                            ui.painter().rect_filled(tab_rect, cr, p.commandbar_bg);
                            ui.painter().rect_stroke(tab_rect, cr, Stroke::new(1.0_f32, p.border_subtle), egui::StrokeKind::Inside);
                            ui.painter().rect_filled(
                                Rect::from_min_max(
                                    Pos2::new(tab_rect.left() + 1.0, tab_rect.bottom() - 2.0),
                                    Pos2::new(tab_rect.right() - 1.0, tab_rect.bottom() + 1.0),
                                ),
                                CornerRadius::ZERO,
                                p.commandbar_bg,
                            );
                            ui.painter().text(
                                Pos2::new(tab_rect.left() + 14.0, tab_rect.center().y),
                                Align2::LEFT_CENTER,
                                icons::HOME,
                                egui::FontId::new(13.5, egui::FontFamily::Name("FluentIcons".into())),
                                p.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(tab_rect.left() + 34.0, tab_rect.center().y),
                                Align2::LEFT_CENTER,
                                "Home",
                                egui::FontId::proportional(12.5),
                                p.text_primary,
                            );
                        }

                        // "+" Add Tab button
                        let (add_slot, add_resp) = ui.allocate_exact_size(Vec2::new(34.0, 40.0), Sense::click());
                        let add_box = Rect::from_center_size(add_slot.center() + Vec2::new(0.0, 2.0), Vec2::splat(26.0));
                        if add_resp.hovered() {
                            ui.painter().rect_filled(add_box, CornerRadius::same(5), p.control_hover);
                        }
                        ui.painter().text(
                            add_box.center(),
                            Align2::CENTER_CENTER,
                            icons::ADD,
                            egui::FontId::new(11.5, egui::FontFamily::Name("FluentIcons".into())),
                            p.text_primary,
                        );
                        if add_resp.on_hover_text("Open another PDF (Ctrl+O)").clicked() {
                            do_open = true;
                        }

                        let caption_w = 138.0_f32;
                        let drag_w = (ui.available_width() - caption_w).max(20.0);
                        let (_, drag_resp) = ui.allocate_exact_size(Vec2::new(drag_w, 40.0), Sense::click_and_drag());
                        if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        if drag_resp.double_clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        }

                        for (glyph, is_close, tip, act) in [
                            (icons::CAPTION_MIN, false, "Minimize", 0u8),
                            (
                                if is_maximized { icons::CAPTION_RESTORE } else { icons::CAPTION_MAX },
                                false,
                                if is_maximized { "Restore" } else { "Maximize" },
                                1u8,
                            ),
                            (icons::CAPTION_CLOSE, true, "Close", 2u8),
                        ] {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(46.0, 40.0), Sense::click());
                            if resp.hovered() {
                                let bg = if is_close {
                                    Color32::from_rgb(196, 43, 28)
                                } else {
                                    p.control_hover
                                };
                                ui.painter().rect_filled(r, CornerRadius::ZERO, bg);
                            }
                            let fg = if is_close && resp.hovered() { Color32::WHITE } else { p.text_primary };
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                glyph,
                                egui::FontId::new(10.0, egui::FontFamily::Name("FluentIcons".into())),
                                fg,
                            );
                            if resp.on_hover_text(tip).clicked() {
                                match act {
                                    0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                                    1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized)),
                                    _ => {
                                        self.persist_session_now();
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                }
                            }
                        }
                    });
                });
        }

        // =========================================================================
        // 2. SINGLE-ROW WINDOWS 11 FLUENT COMMANDBAR + READING PROGRESS LINE (#12)
        // =========================================================================
        let (cur_p, total_p, zoom_pct_hdr, dirty, saving, can_undo, can_redo, can_back, can_fwd) = if has_doc {
            let t = &self.tabs[self.active_tab];
            (
                t.current_page,
                t.page_sizes.len(),
                t.zoom_percent,
                t.dirty,
                t.saving,
                t.undo.can_undo(),
                t.undo.can_redo(),
                !t.nav_back.is_empty(),
                !t.nav_forward.is_empty(),
            )
        } else {
            (0, 0, 100, false, false, false, false, false, false)
        };

        // Zen Mode (#21): ultra-thin 2px top progress line + gentle hover reveal pill at top edge
        if self.zen_mode && has_doc {
            let screen = ctx.screen_rect();
            if total_p > 1 {
                let frac = ((cur_p + 1) as f32 / total_p as f32).clamp(0.0, 1.0);
                ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("zen_prog")))
                    .rect_filled(
                        Rect::from_min_size(screen.left_top(), Vec2::new(screen.width() * frac, 2.5)),
                        CornerRadius::ZERO,
                        p.accent,
                    );
            }
            let hover_top = ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|hp| hp.y < 38.0);
            if hover_top {
                Area::new(Id::new("win11_zen_exit_pill"))
                    .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 10.0))
                    .order(Order::Foreground)
                    .show(ctx, |ui| {
                        fluent_acrylic_frame(&p, 16, 12, 5).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} · Page {} / {}",
                                        self.tabs[self.active_tab].title,
                                        cur_p + 1,
                                        total_p
                                    ))
                                    .size(12.0)
                                    .color(p.text_primary),
                                );
                                if ui.small_button("Command (Ctrl+K)").clicked() {
                                    self.command_palette.open = true;
                                    self.command_palette.focus_input = true;
                                }
                                if ui.small_button("Exit Zen (F10)").clicked() {
                                    self.zen_mode = false;
                                }
                            });
                        });
                    });
            }
        }

        if !self.zen_mode {
        egui::TopBottomPanel::top("win11_commandbar")
            .exact_height(if touch { 46.0 } else { 40.0 })
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(p.commandbar_bg).inner_margin(Margin::symmetric(8, 4)))
            .show(ctx, |ui| {
                let cb_rect = ui.max_rect();
                ui.painter().line_segment(
                    [Pos2::new(cb_rect.left() - 8.0, cb_rect.bottom() + 3.5), Pos2::new(cb_rect.right() + 8.0, cb_rect.bottom() + 3.5)],
                    Stroke::new(1.0_f32, p.border_subtle),
                );

                // Subtle Reading Progress Bar along bottom edge of CommandBar (#12)!
                if has_doc && self.prefs.show_progress_bar && total_p > 1 {
                    let frac = ((cur_p + 1) as f32 / total_p as f32).clamp(0.0, 1.0);
                    let full_w = cb_rect.width() + 16.0;
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(cb_rect.left() - 8.0, cb_rect.bottom() + 1.5),
                            Vec2::new(full_w * frac, 2.5),
                        ),
                        CornerRadius::ZERO,
                        p.accent,
                    );
                }

                let wide_bar = cb_rect.width() >= 1220.0;
                let med_bar = cb_rect.width() >= 1065.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;

                    // LEFT: Home, Sidebar, Open, Save, Print
                    if toolbar_icon_btn(ui, icons::HOME, false, true, &p, touch, "Home & Virtual PDF Folders").clicked() {
                        go_home = true;
                    }
                    if toolbar_icon_btn(
                        ui,
                        icons::NAV_PANE,
                        has_doc && self.prefs.sidebar_open,
                        has_doc,
                        &p,
                        touch,
                        "Contents, Pages Organizer, Notes & Info",
                    )
                    .clicked()
                    {
                        do_toggle_sidebar = true;
                    }
                    if toolbar_icon_btn(ui, icons::OPEN, false, true, &p, touch, "Open PDF (Ctrl+O)").clicked() {
                        do_open = true;
                    }
                    if toolbar_icon_btn(
                        ui,
                        icons::SAVE,
                        dirty,
                        has_doc && !saving,
                        &p,
                        touch,
                        if dirty { "Save unsaved changes (Ctrl+S)" } else { "Save (Ctrl+S)" },
                    )
                    .clicked()
                    {
                        do_save = true;
                    }
                    if toolbar_icon_btn(ui, icons::PRINT, false, has_doc, &p, touch, "Print PDF (Ctrl+P)").clicked() {
                        do_print = true;
                    }

                    commandbar_divider(ui, &p, 20.0);

                    // NAVIGATION: Back / Forward History + Page Jumper
                    if toolbar_icon_btn(ui, icons::BACK, false, has_doc && can_back, &p, touch, "Back (Alt+Left)").clicked() {
                        do_nav_back = true;
                    }
                    if toolbar_icon_btn(ui, icons::FORWARD, false, has_doc && can_fwd, &p, touch, "Forward (Alt+Right)").clicked() {
                        do_nav_fwd = true;
                    }
                    if med_bar
                        && toolbar_icon_btn(ui, icons::CHEVRON_UP, false, has_doc && cur_p > 0, &p, touch, "Previous page").clicked()
                    {
                        let step = if self.prefs.two_page_spread { 2 } else { 1 };
                        let next = cur_p.saturating_sub(step);
                        self.tabs[self.active_tab].jump_to_page(next, false);
                    }
                    {
                        let mut dummy = "1".to_string();
                        let buf = if has_doc {
                            &mut self.tabs[self.active_tab].page_jump_draft
                        } else {
                            &mut dummy
                        };
                        let box_h = if touch { 30.0 } else { 25.0 };
                        let jump_resp = ui.add_enabled(
                            has_doc,
                            egui::TextEdit::singleline(buf)
                                .desired_width(38.0)
                                .min_size(Vec2::new(38.0, box_h))
                                .horizontal_align(egui::Align::Center),
                        );
                        if has_doc && jump_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            let t = &mut self.tabs[self.active_tab];
                            if let Ok(n) = t.page_jump_draft.trim().parse::<usize>() {
                                let target = n.saturating_sub(1).min(total_p.saturating_sub(1));
                                t.jump_to_page(target, true);
                            } else {
                                t.page_jump_draft = (t.current_page + 1).to_string();
                            }
                        }
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new(format!("of {total_p}")).size(11.5).color(p.text_secondary));
                    ui.add_space(2.0);
                    if med_bar
                        && toolbar_icon_btn(ui, icons::CHEVRON_DOWN, false, has_doc && cur_p + 1 < total_p, &p, touch, "Next page").clicked()
                    {
                        let step = if self.prefs.two_page_spread { 2 } else { 1 };
                        let next = (cur_p + step).min(total_p.saturating_sub(1));
                        self.tabs[self.active_tab].jump_to_page(next, false);
                    }

                    commandbar_divider(ui, &p, 20.0);

                    // VIEW: Zoom (when wide enough; also always in Floating Mini-Status Capsule), Rotate, Two-Page, Crop
                    if med_bar {
                        if toolbar_icon_btn(ui, icons::ZOOM_OUT, false, has_doc, &p, touch, "Zoom out (Ctrl+-)").clicked() {
                            do_zoom_out = true;
                        }
                        let z_size = Vec2::new(54.0, if touch { 36.0 } else { 30.0 });
                        let (z_rect, z_btn) = ui.allocate_exact_size(z_size, if has_doc { Sense::click() } else { Sense::hover() });
                        if has_doc && z_btn.hovered() {
                            ui.painter().rect_filled(z_rect, CornerRadius::same(5), p.control_hover);
                        }
                        let z_fg = if has_doc { p.text_primary } else { p.text_secondary.gamma_multiply(0.55) };
                        ui.painter().text(
                            Pos2::new(z_rect.center().x - 5.0, z_rect.center().y),
                            Align2::CENTER_CENTER,
                            format!("{zoom_pct_hdr}%"),
                            egui::FontId::proportional(11.5),
                            z_fg,
                        );
                        ui.painter().text(
                            Pos2::new(z_rect.right() - 7.0, z_rect.center().y),
                            Align2::CENTER_CENTER,
                            icons::CHEVRON_DOWN,
                            egui::FontId::new(8.5, egui::FontFamily::Name("FluentIcons".into())),
                            z_fg,
                        );
                        if has_doc && z_btn.on_hover_text("Zoom level & fit options").clicked() {
                            let anchor = Pos2::new(z_rect.left(), z_rect.bottom() + 4.0);
                            self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Zoom, _))) {
                                None
                            } else {
                                Some((ToolbarFlyout::Zoom, anchor))
                            };
                        }
                        if toolbar_icon_btn(ui, icons::ZOOM_IN, false, has_doc, &p, touch, "Zoom in (Ctrl++)").clicked() {
                            do_zoom_in = true;
                        }
                    }
                    if toolbar_icon_btn(ui, icons::ROTATE, false, has_doc, &p, touch, "Rotate view 90°").clicked() {
                        do_rotate = true;
                    }
                    if toolbar_icon_btn(
                        ui,
                        icons::TWO_PAGE,
                        has_doc && self.prefs.two_page_spread,
                        has_doc,
                        &p,
                        touch,
                        "Two-Page Spread book view",
                    )
                    .clicked()
                    {
                        do_toggle_spread = true;
                    }
                    if toolbar_icon_btn(
                        ui,
                        icons::CROP,
                        has_doc && self.prefs.trim_margins,
                        has_doc,
                        &p,
                        touch,
                        "Smart Margin Auto-Crop (trim white page borders)",
                    )
                    .clicked()
                    {
                        do_toggle_crop = true;
                    }

                    commandbar_divider(ui, &p, 20.0);

                    // ANNOTATIONS: Highlight, Underline, Pen (+ Shapes/Eraser/Text/Image on wide windows; also in bottom bar), Undo, Redo
                    let hl_act = has_doc && matches!(self.active_tool, Tool::Highlight1 | Tool::Highlight2);
                    if toolbar_icon_btn(ui, icons::HIGHLIGHT, hl_act, has_doc, &p, touch, "Highlight (Text-Snap locked / Freehand)").clicked() {
                        self.active_tool = if hl_act { Tool::Select } else { Tool::Highlight1 };
                    }
                    let hl_dd = toolbar_chevron_btn(ui, has_doc, &p, touch, "Highlighter colors (incl. Red, Green, Black)");
                    if hl_dd.clicked() {
                        let anchor = Pos2::new(hl_dd.rect.left() - 32.0, hl_dd.rect.bottom() + 4.0);
                        self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Highlight, _))) {
                            None
                        } else {
                            Some((ToolbarFlyout::Highlight, anchor))
                        };
                    }

                    let ul_act = has_doc && self.active_tool == Tool::Underline1;
                    if toolbar_icon_btn(ui, icons::UNDERLINE, ul_act, has_doc, &p, touch, "Underline (Text-Snap locked / Freehand)").clicked() {
                        self.active_tool = if ul_act { Tool::Select } else { Tool::Underline1 };
                    }
                    let ul_dd = toolbar_chevron_btn(ui, has_doc, &p, touch, "Underline colors, thickness & mode");
                    if ul_dd.clicked() {
                        let anchor = Pos2::new(ul_dd.rect.left() - 32.0, ul_dd.rect.bottom() + 4.0);
                        self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Underline, _))) {
                            None
                        } else {
                            Some((ToolbarFlyout::Underline, anchor))
                        };
                    }

                    let pen_act = has_doc && matches!(self.active_tool, Tool::Pen1 | Tool::Pen2);
                    if toolbar_icon_btn(ui, icons::PEN, pen_act, has_doc, &p, touch, "XP-Pen / Pen Ink").clicked() {
                        self.active_tool = if pen_act { Tool::Select } else { Tool::Pen1 };
                    }
                    let pen_dd = toolbar_chevron_btn(ui, has_doc, &p, touch, "Pen colors, pressure curve & stabilizer");
                    if pen_dd.clicked() {
                        let anchor = Pos2::new(pen_dd.rect.left() - 32.0, pen_dd.rect.bottom() + 4.0);
                        self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Pen, _))) {
                            None
                        } else {
                            Some((ToolbarFlyout::Pen, anchor))
                        };
                    }

                    if wide_bar {
                        let shp_act = has_doc && matches!(self.active_tool, Tool::Rectangle | Tool::Ellipse | Tool::Arrow);
                        if toolbar_icon_btn(ui, icons::SHAPES, shp_act, has_doc, &p, touch, "Rich Shapes (Rect, Circle, Arrow)").clicked() {
                            self.active_tool = if shp_act { Tool::Select } else { self.last_shape_tool };
                        }
                        let shp_dd = toolbar_chevron_btn(ui, has_doc, &p, touch, "Shape style, dashed, fill & opacity");
                        if shp_dd.clicked() {
                            let anchor = Pos2::new(shp_dd.rect.left() - 32.0, shp_dd.rect.bottom() + 4.0);
                            self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Shapes, _))) {
                                None
                            } else {
                                Some((ToolbarFlyout::Shapes, anchor))
                            };
                        }

                        let er_act = has_doc && self.active_tool == Tool::Eraser;
                        if toolbar_icon_btn(ui, icons::ERASER, er_act, has_doc, &p, touch, "Eraser").clicked() {
                            self.active_tool = if er_act { Tool::Select } else { Tool::Eraser };
                        }

                        let tx_act = has_doc && self.active_tool == Tool::WriteText;
                        if toolbar_icon_btn(ui, icons::TEXT, tx_act, has_doc, &p, touch, "Rich Write on PDF").clicked() {
                            self.active_tool = if tx_act { Tool::Select } else { Tool::WriteText };
                        }
                        let tx_dd = toolbar_chevron_btn(ui, has_doc, &p, touch, "Font, Bold, Italic & Card fill");
                        if tx_dd.clicked() {
                            let anchor = Pos2::new(tx_dd.rect.left() - 32.0, tx_dd.rect.bottom() + 4.0);
                            self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Text, _))) {
                                None
                            } else {
                                Some((ToolbarFlyout::Text, anchor))
                            };
                        }

                        if toolbar_icon_btn(ui, icons::IMAGE, false, has_doc, &p, touch, "Paste image (Ctrl+V)").clicked() {
                            do_paste = true;
                        }
                    }
                    if toolbar_icon_btn(ui, icons::UNDO, false, has_doc && can_undo, &p, touch, "Undo (Ctrl+Z)").clicked() {
                        do_undo = true;
                    }
                    if toolbar_icon_btn(ui, icons::REDO, false, has_doc && can_redo, &p, touch, "Redo (Ctrl+Y)").clicked() {
                        do_redo = true;
                    }

                    // RIGHT: Command Palette, Search, Bookmark, Read Aloud, Split-Screen, Theme, Fullscreen, More
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;

                        let more_btn = toolbar_icon_btn(ui, icons::MORE, false, true, &p, touch, "More options, Redact, Signatures, OCR & Diagnostics");
                        if more_btn.clicked() {
                            let anchor = Pos2::new(more_btn.rect.right() - 258.0, more_btn.rect.bottom() + 4.0);
                            self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::More, _))) {
                                None
                            } else {
                                Some((ToolbarFlyout::More, anchor))
                            };
                        }
                        let fs_icon = if self.fullscreen { icons::EXIT_FULLSCREEN } else { icons::FULLSCREEN };
                        if toolbar_icon_btn(ui, fs_icon, self.fullscreen, true, &p, touch, "Full screen (F11)").clicked() {
                            do_toggle_fullscreen = true;
                        }
                        let theme_glyph = match self.prefs.theme {
                            AppTheme::Dark => icons::MOON,
                            AppTheme::Sepia => icons::SUN,
                            AppTheme::Light => icons::MOON,
                        };
                        let theme_btn = toolbar_icon_btn(
                            ui,
                            theme_glyph,
                            self.prefs.theme != AppTheme::Light,
                            true,
                            &p,
                            touch,
                            "Reading Theme, Mica Material & Palette: click to configure · right-click to cycle",
                        );
                        if theme_btn.clicked() {
                            let anchor = Pos2::new(theme_btn.rect.right() - 220.0, theme_btn.rect.bottom() + 4.0);
                            self.open_flyout = if matches!(self.open_flyout, Some((ToolbarFlyout::Theme, _))) {
                                None
                            } else {
                                Some((ToolbarFlyout::Theme, anchor))
                            };
                        } else if theme_btn.secondary_clicked() {
                            self.cycle_theme_quick(ctx);
                        }
                        if (wide_bar || self.tabs.len() >= 2)
                            && toolbar_icon_btn(
                                ui,
                                icons::SPLIT_VIEW,
                                has_doc && self.split_tab.is_some(),
                                has_doc && self.tabs.len() >= 2,
                                &p,
                                touch,
                                "Split-Screen Compare two open PDFs side-by-side",
                            )
                            .clicked()
                        {
                            do_toggle_split = true;
                        }
                        if toolbar_icon_btn(
                            ui,
                            icons::SPEAKER,
                            has_doc && self.read_aloud_state.active,
                            has_doc,
                            &p,
                            touch,
                            "Read aloud (Ctrl+Shift+U — text & scanned PDFs)",
                        )
                        .clicked()
                        {
                            if self.read_aloud_state.active {
                                self.stop_read_aloud();
                            } else {
                                self.start_read_aloud_current_page();
                            }
                        }
                        if toolbar_icon_btn(ui, icons::BOOKMARK, false, has_doc, &p, touch, "Bookmark current page (Ctrl+D)").clicked() {
                            do_bookmark = true;
                        }
                        if toolbar_icon_btn(ui, icons::SEARCH, has_doc && self.search_open, has_doc, &p, touch, "Find in PDF or all open tabs (Ctrl+F)").clicked() {
                            self.search_open = !self.search_open;
                        }
                        if toolbar_icon_btn(ui, icons::BOLT, self.command_palette.open, true, &p, touch, "Spotlight Command Palette (Ctrl+K)").clicked() {
                            self.command_palette.open = !self.command_palette.open;
                            self.command_palette.query.clear();
                            self.command_palette.focus_input = true;
                        }
                    });
                });
            });
        } // end !self.zen_mode

        // Process Top Chrome Actions
        if go_home {
            self.on_home = true;
            self.open_flyout = None;
            self.persist_session_now();
        }
        if do_toggle_fullscreen {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if do_toggle_sidebar {
            self.prefs.sidebar_open = !self.prefs.sidebar_open;
            self.library.save_prefs(&self.prefs);
        }
        if do_toggle_spread {
            self.prefs.two_page_spread = !self.prefs.two_page_spread;
            self.library.save_prefs(&self.prefs);
            self.status_msg = if self.prefs.two_page_spread {
                "Two-Page Spread enabled".into()
            } else {
                "Single-page scroll view".into()
            };
        }
        if do_toggle_crop {
            self.prefs.trim_margins = !self.prefs.trim_margins;
            self.library.save_prefs(&self.prefs);
            self.status_msg = if self.prefs.trim_margins {
                "Smart Margin Auto-Crop enabled — trimming blank borders".into()
            } else {
                "Full page margins restored".into()
            };
        }
        if do_toggle_split && self.tabs.len() >= 2 {
            if self.split_tab.is_some() {
                self.split_tab = None;
                self.status_msg = "Closed Split-Screen view".into();
            } else {
                let other = (0..self.tabs.len()).find(|&i| i != self.active_tab);
                self.split_tab = other;
                if let Some(oi) = other {
                    self.status_msg = format!("Split-Screen comparing with '{}'", self.tabs[oi].title);
                }
            }
            self.persist_session_now();
        }
        if let Some(i) = split_pick_idx {
            if i != self.active_tab && i < self.tabs.len() {
                self.split_tab = Some(i);
                self.on_home = false;
                self.status_msg = format!("Split-Screen comparing with '{}'", self.tabs[i].title);
                self.persist_session_now();
            }
        }
        if let Some(i) = tear_off_tab_idx {
            if let Some(tab) = self.tabs.get(i) {
                let path = tab.path.clone();
                let pg = tab.current_page;
                match spawn_new_window(&path, pg) {
                    Ok(()) => {
                        self.close_tab_at(i);
                        self.status_msg = "Opened tab in new independent window".into();
                    }
                    Err(e) => self.status_msg = e,
                }
            }
        }
        if let Some(i) = switch_tab_idx {
            if self.split_tab == Some(i) {
                self.split_tab = Some(self.active_tab);
            }
            self.active_tab = i;
            self.on_home = false;
            self.open_flyout = None;
            self.persist_session_now();
        }
        if let Some(i) = close_tab_idx {
            self.close_tab_at(i);
        }
        if do_open {
            self.open_pdf_dialog();
        }
        if do_save {
            self.save_active_tab(false);
        }
        if do_print {
            self.print_active_tab();
        }
        if do_bookmark {
            self.add_quick_bookmark_current_page();
        }
        if do_nav_back && has_doc {
            if self.tabs[self.active_tab].navigate_back() {
                self.status_msg = format!("Back to page {}", self.tabs[self.active_tab].current_page + 1);
            }
        }
        if do_nav_fwd && has_doc {
            if self.tabs[self.active_tab].navigate_forward() {
                self.status_msg = format!("Forward to page {}", self.tabs[self.active_tab].current_page + 1);
            }
        }
        if do_paste {
            self.paste_clipboard_image(None, None);
        }
        if do_zoom_in {
            self.apply_reader_events(vec![ReaderEvent::ZoomIn]);
        }
        if do_zoom_out {
            self.apply_reader_events(vec![ReaderEvent::ZoomOut]);
        }
        if do_rotate && has_doc {
            let t = &mut self.tabs[self.active_tab];
            t.rotation_deg = (t.rotation_deg + 90) % 360;
            t.page_textures.clear();
            t.in_flight_renders.clear();
            t.fallback_textures.clear();
            t.page_crops.clear();
        }
        if do_undo && has_doc {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(prev) = tab.undo.undo(&tab.annotations, &tab.bookmarks) {
                tab.annotations = prev.annotations;
                tab.bookmarks = prev.bookmarks;
                tab.annot_rev += 1;
                tab.dirty = true;
            }
        }
        if do_redo && has_doc {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(next) = tab.undo.redo(&tab.annotations, &tab.bookmarks) {
                tab.annotations = next.annotations;
                tab.bookmarks = next.bookmarks;
                tab.annot_rev += 1;
                tab.dirty = true;
            }
        }

        self.draw_toolbar_flyout(ctx, &p);

        // =========================================================================
        // 3. AESTHETIC HOME LIBRARY + VIRTUAL FOLDERS
        // =========================================================================
        if self.on_home || self.tabs.is_empty() {
            let mut home_action = None;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(p.canvas_bg))
                .show(ctx, |ui| {
                    home_action = draw_home_ui(
                        ctx,
                        ui,
                        &self.app_logo,
                        &self.library,
                        &mut self.cover_textures,
                        &mut self.home_search,
                        &mut self.home_ui,
                        &p,
                        self.prefs.touch_mode,
                        &self.status_msg,
                    );
                });
            if let Some(act) = home_action {
                match act {
                    HomeAction::OpenFileDialog => self.open_pdf_dialog(),
                    HomeAction::OpenPath(path) => self.request_open_pdf(&path, None),
                    HomeAction::OpenWelcomeGuide => self.open_welcome_guide(),
                    HomeAction::TogglePin(id) => self.library.toggle_pin(&id),
                    HomeAction::RemoveEntry(id) => {
                        self.cover_textures.remove(&id);
                        self.library.remove_entry(&id);
                    }
                    HomeAction::RevealInExplorer(path) => reveal_in_explorer(&path),
                    HomeAction::RefreshLive => {
                        self.library.refresh_live_metadata();
                        self.status_msg = "Refreshed live PDF status from disk".into();
                    }
                    HomeAction::ClearRecent => {
                        self.cover_textures.clear();
                        self.library.clear_recent();
                        self.status_msg = "Cleared unfiled recent list (pinned & foldered books kept)".into();
                    }
                    HomeAction::CreateFolder { name, color } => {
                        if let Some(fid) = self.library.create_folder(&name, color) {
                            self.home_ui.filter = crate::ui_home::HomeFolderFilter::Folder(fid);
                            self.status_msg = format!("Created folder '{name}'");
                        }
                    }
                    HomeAction::RenameFolder { id, name } => {
                        self.library.rename_folder(&id, &name);
                        self.status_msg = format!("Renamed folder to '{name}'");
                    }
                    HomeAction::DeleteFolder(id) => {
                        self.library.delete_folder(&id);
                        self.status_msg = "Deleted folder (PDFs remain in All PDFs)".into();
                    }
                    HomeAction::MoveEntryToFolder { entry_id, folder_id } => {
                        let fname = self
                            .library
                            .folder_name(folder_id.as_deref())
                            .unwrap_or("Unfiled")
                            .to_string();
                        self.library.set_entry_folder(&entry_id, folder_id);
                        self.status_msg = format!("Moved PDF card to '{fname}'");
                    }
                }
            }
            return;
        }

        // Crash-Safe Recovery Banner (#18) if unsaved annotations exist from an interrupted session!
        if self.tabs[self.active_tab].pending_recovery.is_some() {
            let mut restore_now = false;
            let mut discard_now = false;
            egui::TopBottomPanel::top("win11_recovery_banner")
                .exact_height(36.0)
                .frame(egui::Frame::NONE.fill(p.accent.gamma_multiply(0.18)).inner_margin(Margin::symmetric(14, 6)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(icon_text(icons::BOLT, 13.5, p.accent));
                        ui.label(
                            RichText::new("Recovered unsaved annotations from your last session.")
                                .size(12.5)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Restore").size(12.0).color(p.accent_text))
                                    .fill(p.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(5)),
                            )
                            .clicked()
                        {
                            restore_now = true;
                        }
                        if ui.button("Discard").clicked() {
                            discard_now = true;
                        }
                    });
                });
            if restore_now {
                let tab = &mut self.tabs[self.active_tab];
                if let Some(snap) = tab.pending_recovery.take() {
                    let count = snap.annotations.len();
                    for mut a in snap.annotations {
                        a.id = tab.next_annot_id;
                        tab.next_annot_id += 1;
                        tab.annotations.push(a);
                    }
                    tab.annot_rev += 1;
                    tab.dirty = true;
                    self.status_msg = format!("Restored {count} recovered annotation(s) — press Ctrl+S to save");
                }
            } else if discard_now {
                let tab = &mut self.tabs[self.active_tab];
                tab.pending_recovery = None;
                self.library.clear_recovery_snapshot(&tab.path.to_string_lossy());
                self.status_msg = "Discarded old recovery snapshot".into();
            }
        }

        // Pending Permanent Redactions Banner (#14)
        let pending_redactions_cnt = self.tabs[self.active_tab]
            .annotations
            .iter()
            .filter(|a| !a.is_deleted && matches!(a.kind, AnnotationKind::Redaction { applied: false, .. }))
            .count();
        if pending_redactions_cnt > 0 && !self.zen_mode {
            let mut apply_now = false;
            let mut clear_reds = false;
            egui::TopBottomPanel::top("win11_redaction_banner")
                .exact_height(36.0)
                .frame(egui::Frame::NONE.fill(p.danger.gamma_multiply(0.16)).inner_margin(Margin::symmetric(14, 6)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(icon_text(icons::REDACT, 13.5, p.danger));
                        ui.label(
                            RichText::new(format!(
                                "{pending_redactions_cnt} redaction box(es) marked — apply to permanently strip underlying PDF text."
                            ))
                            .size(12.0)
                            .strong()
                            .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Apply Redactions Permanently").size(11.5).color(Color32::WHITE))
                                    .fill(p.danger)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            apply_now = true;
                        }
                        if ui.small_button("Clear Marks").clicked() {
                            clear_reds = true;
                        }
                    });
                });
            if apply_now {
                self.apply_pending_redactions_active_tab();
            } else if clear_reds {
                let tab = &mut self.tabs[self.active_tab];
                tab.annotations.retain(|a| !matches!(a.kind, AnnotationKind::Redaction { applied: false, .. }));
                self.status_msg = "Cleared pending redaction marks".into();
            }
        }

        // Top-Right Floating Acrylic Find Bar (Streaming Search + Case/WholeWord/Regex + Match Snippets #12!)
        let mut jump_to_tab_hit: Option<(usize, usize)> = None;
        let mut jump_to_hit_idx: Option<usize> = None;
        if self.search_open {
            Area::new(Id::new("win11_floating_find_bar"))
                .anchor(Align2::RIGHT_TOP, Vec2::new(-22.0, if self.fullscreen || self.zen_mode { 54.0 } else { 92.0 }))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(&p, 10, 10, 7).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let tab = &mut self.tabs[self.active_tab];
                                let resp = ui.add_sized(
                                    [186.0, 26.0],
                                    egui::TextEdit::singleline(&mut tab.search_query).hint_text("Find text or regex..."),
                                );
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    do_search = true;
                                }
                                if ui
                                    .selectable_label(self.search_options.case_sensitive, "Aa")
                                    .on_hover_text("Match case")
                                    .clicked()
                                {
                                    self.search_options.case_sensitive = !self.search_options.case_sensitive;
                                    if !tab.search_query.trim().is_empty() {
                                        do_search = true;
                                    }
                                }
                                if ui
                                    .selectable_label(self.search_options.whole_word, "W")
                                    .on_hover_text("Match whole word")
                                    .clicked()
                                {
                                    self.search_options.whole_word = !self.search_options.whole_word;
                                    if !tab.search_query.trim().is_empty() {
                                        do_search = true;
                                    }
                                }
                                if ui
                                    .selectable_label(self.search_options.use_regex, ".*")
                                    .on_hover_text("Regular expression search")
                                    .clicked()
                                {
                                    self.search_options.use_regex = !self.search_options.use_regex;
                                    if !tab.search_query.trim().is_empty() {
                                        do_search = true;
                                    }
                                }
                                if ui
                                    .selectable_label(self.search_all_tabs, "All")
                                    .on_hover_text("Search across every open PDF tab")
                                    .clicked()
                                {
                                    self.search_all_tabs = !self.search_all_tabs;
                                    if !tab.search_query.trim().is_empty() {
                                        do_search = true;
                                    }
                                }
                                let n = tab.search_hits.len();
                                let count_txt = if tab.search_running {
                                    format!("{n}…")
                                } else if n == 0 {
                                    "0/0".to_string()
                                } else {
                                    format!("{}/{}", tab.search_cursor + 1, n)
                                };
                                ui.label(RichText::new(count_txt).size(11.5).color(p.text_secondary));
                                if toolbar_icon_btn(ui, icons::SEARCH, false, true, &p, false, "Search").clicked() {
                                    do_search = true;
                                }
                                if toolbar_icon_btn(ui, icons::CHEVRON_UP, false, n > 0, &p, false, "Previous match").clicked() {
                                    tab.search_cursor = if tab.search_cursor == 0 { n - 1 } else { tab.search_cursor - 1 };
                                    let pg = tab.search_hits[tab.search_cursor].page_index;
                                    tab.jump_to_page(pg, true);
                                }
                                if toolbar_icon_btn(ui, icons::CHEVRON_DOWN, false, n > 0, &p, false, "Next match").clicked() {
                                    tab.search_cursor = (tab.search_cursor + 1) % n;
                                    let pg = tab.search_hits[tab.search_cursor].page_index;
                                    tab.jump_to_page(pg, true);
                                }
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, &p, false, "Close (Esc)").clicked() {
                                    self.search_open = false;
                                }
                            });

                            // Clickable match snippet preview list (#12)!
                            let hits_len = self.tabs[self.active_tab].search_hits.len();
                            if hits_len > 0 {
                                ui.add_space(4.0);
                                ui.separator();
                                egui::ScrollArea::vertical().max_height(132.0).show(ui, |ui| {
                                    let cur_c = self.tabs[self.active_tab].search_cursor;
                                    for (hi, h) in self.tabs[self.active_tab].search_hits.iter().take(40).enumerate() {
                                        let label = format!("p.{}  {}", h.page_index + 1, h.snippet);
                                        if ui.selectable_label(hi == cur_c, RichText::new(label).size(11.5)).clicked() {
                                            jump_to_hit_idx = Some(hi);
                                        }
                                    }
                                });
                            }

                            if self.search_all_tabs && self.tabs.len() > 1 {
                                let tab_summaries: Vec<(usize, String, usize, Option<usize>)> = self
                                    .tabs
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, t)| !t.search_hits.is_empty())
                                    .map(|(idx, t)| {
                                        (
                                            idx,
                                            t.title.clone(),
                                            t.search_hits.len(),
                                            t.search_hits.first().map(|h| h.page_index),
                                        )
                                    })
                                    .collect();
                                if !tab_summaries.is_empty() {
                                    ui.add_space(4.0);
                                    ui.separator();
                                    ui.horizontal_wrapped(|ui| {
                                        for (tidx, title, cnt, first_pg) in tab_summaries {
                                            if ui
                                                .small_button(format!("{title} ({cnt})"))
                                                .clicked()
                                            {
                                                if let Some(pg) = first_pg {
                                                    jump_to_tab_hit = Some((tidx, pg));
                                                }
                                            }
                                        }
                                    });
                                }
                            }
                        });
                    });
                });
        }
        if let Some(hi) = jump_to_hit_idx {
            let tab = &mut self.tabs[self.active_tab];
            if hi < tab.search_hits.len() {
                tab.search_cursor = hi;
                let pg = tab.search_hits[hi].page_index;
                tab.jump_to_page(pg, true);
            }
        }
        if let Some((tidx, pg)) = jump_to_tab_hit {
            if tidx < self.tabs.len() {
                self.active_tab = tidx;
                self.tabs[tidx].jump_to_page(pg, true);
            }
        }
        if do_search {
            self.run_active_search();
        }

        // Resizable Windows 11 Contents / Pages Organizer / Notes Summary / Info Side Pane (hidden in Zen Mode!)
        let prev_w = self.prefs.sidebar_width;
        let sidebar_action = if !self.zen_mode {
            let tab = &self.tabs[self.active_tab];
            draw_sidebar_panel(
                ctx,
                &mut self.prefs.sidebar_open,
                &mut self.prefs.sidebar_width,
                &mut self.sidebar_tab,
                &mut self.toc_editor,
                &tab.bookmarks,
                &tab.annotations,
                tab.page_sizes.len(),
                tab.current_page,
                &tab.security,
                &tab.signatures,
                self.prefs.hide_all_annotations,
                &tab.thumb_textures,
                &p,
                self.prefs.touch_mode,
            )
        } else {
            None
        };
        if (self.prefs.sidebar_width - prev_w).abs() > 1.0 {
            self.library.save_prefs(&self.prefs);
        }
        if let Some(sa) = sidebar_action {
            match sa {
                SidebarAction::JumpToPage(pg) => {
                    self.tabs[self.active_tab].jump_to_page(pg, true);
                }
                SidebarAction::SaveBookmark {
                    edit_id,
                    parent_id,
                    title,
                    page_index,
                    color,
                } => {
                    let tab = &mut self.tabs[self.active_tab];
                    tab.undo.record("Edit Contents", &tab.annotations, &tab.bookmarks);
                    if let Some(eid) = edit_id {
                        if let Some(b) = tab.bookmarks.iter_mut().find(|b| b.id == eid) {
                            b.title = title;
                            b.page_index = page_index;
                            b.color = color;
                        }
                    } else {
                        let depth = parent_id
                            .and_then(|pid| tab.bookmarks.iter().find(|b| b.id == pid).map(|b| b.depth + 1))
                            .unwrap_or(0);
                        let id = tab.next_bookmark_id;
                        tab.next_bookmark_id += 1;
                        tab.bookmarks.push(BookmarkEntry {
                            id,
                            parent_id,
                            title,
                            page_index,
                            depth,
                            color,
                        });
                    }
                    self.library
                        .save_custom_toc(&tab.path.to_string_lossy(), &tab.bookmarks);
                    self.status_msg = "Saved bookmark".into();
                }
                SidebarAction::MoveBookmark { id, delta } => {
                    let tab = &mut self.tabs[self.active_tab];
                    if let Some(pos) = tab.bookmarks.iter().position(|b| b.id == id) {
                        let target = if delta < 0 && pos > 0 {
                            Some(pos - 1)
                        } else if delta > 0 && pos + 1 < tab.bookmarks.len() {
                            Some(pos + 1)
                        } else {
                            None
                        };
                        if let Some(t) = target {
                            tab.undo.record("Reorder Contents", &tab.annotations, &tab.bookmarks);
                            tab.bookmarks.swap(pos, t);
                            self.library
                                .save_custom_toc(&tab.path.to_string_lossy(), &tab.bookmarks);
                        }
                    }
                }
                SidebarAction::DeleteBookmark(id) => {
                    let tab = &mut self.tabs[self.active_tab];
                    tab.undo.record("Remove Bookmark", &tab.annotations, &tab.bookmarks);
                    tab.bookmarks.retain(|b| b.id != id && b.parent_id != Some(id));
                    self.library
                        .save_custom_toc(&tab.path.to_string_lossy(), &tab.bookmarks);
                }
                SidebarAction::RequestThumb(page_index) => {
                    let tab = &mut self.tabs[self.active_tab];
                    if !tab.in_flight_thumbs.contains(&page_index) {
                        tab.in_flight_thumbs.insert(page_index);
                        self.worker.send(WorkerCmd::RenderThumb {
                            tab_id: tab.tab_id,
                            page_index,
                            rotation: tab.rotation_deg,
                        });
                    }
                }
                SidebarAction::DeleteAnnotation(id) => {
                    self.apply_reader_events(vec![ReaderEvent::DeleteAnnotation(id)]);
                }
                SidebarAction::ExportNotesMarkdown => {
                    self.export_notes_markdown();
                }
                SidebarAction::ExportAnnotatedPages => {
                    self.export_annotated_pages_active_tab();
                }
                SidebarAction::FlattenAnnotations => {
                    self.flatten_annotations_active_tab();
                }
                SidebarAction::ToggleHideAllAnnotations => {
                    self.prefs.hide_all_annotations = !self.prefs.hide_all_annotations;
                    self.library.save_prefs(&self.prefs);
                }
                SidebarAction::OpenSignaturePad => {
                    self.signature_pad.open = true;
                }
                SidebarAction::ApplyRedactions => {
                    self.apply_pending_redactions_active_tab();
                }
                SidebarAction::StripMetadata => {
                    self.strip_metadata_active_tab();
                }
                SidebarAction::OrganizePages(op) => {
                    let tid = self.tabs[self.active_tab].tab_id;
                    self.status_msg = "Updating PDF pages...".into();
                    self.worker.send(WorkerCmd::ReorganizePages { tab_id: tid, op });
                }
                SidebarAction::PickMergePdf { after_index } => {
                    if let Some(merge_path) = rfd::FileDialog::new()
                        .set_title("Choose PDF to Merge")
                        .add_filter("PDF Documents", &["pdf"])
                        .pick_file()
                    {
                        let tid = self.tabs[self.active_tab].tab_id;
                        self.status_msg = "Merging PDF pages...".into();
                        self.worker.send(WorkerCmd::ReorganizePages {
                            tab_id: tid,
                            op: PageOrganizerOp::MergePdf {
                                merge_path,
                                after_index,
                            },
                        });
                    }
                }
            }
        }

        // =========================================================================
        // 4. MAIN PDF VIEWPORT (Single-Page / Two-Page Spread / Split-Screen Compare + Adaptive Prefetch!)
        // =========================================================================
        let mut reader_events: Vec<ReaderEvent> = Vec::new();
        let tint_mode = self.active_tint_mode();
        let active_tool = self.active_tool;
        let two_page_spread = self.prefs.two_page_spread && self.split_tab.is_none();
        let trim_margins = self.prefs.trim_margins;
        let split_idx_valid = self
            .split_tab
            .filter(|&si| si < self.tabs.len() && si != self.active_tab);

        // Optional Right Split-Screen Compare Pane (#2b)
        if let Some(si) = split_idx_valid {
            let mut close_split = false;
            let mut swap_split = false;
            let panel_w = (ctx.available_rect().width() * 0.46).clamp(300.0, 900.0);
            egui::SidePanel::right("win11_split_compare_pane")
                .exact_width(panel_w)
                .resizable(false)
                .frame(
                    egui::Frame::NONE
                        .fill(p.canvas_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle)),
                )
                .show(ctx, |ui| {
                    let ppp = ctx.pixels_per_point();
                    let stab = &mut self.tabs[si];
                    // Compact Split Pane Header
                    egui::Frame::NONE
                        .fill(p.commandbar_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(icon_text(icons::SPLIT_VIEW, 13.0, p.accent));
                                ui.label(RichText::new(&stab.title).strong().size(12.5).color(p.text_primary));
                                ui.label(
                                    RichText::new(format!("p.{}/{}", stab.current_page + 1, stab.page_sizes.len()))
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if toolbar_icon_btn(ui, icons::CANCEL, false, true, &p, false, "Close split view").clicked() {
                                        close_split = true;
                                    }
                                    if ui.small_button("Make Active").on_hover_text("Swap panes to annotate this PDF").clicked() {
                                        swap_split = true;
                                    }
                                    if toolbar_icon_btn(ui, icons::ADD, false, true, &p, false, "Zoom in right pane").clicked() {
                                        stab.zoom_percent = (stab.zoom_percent + 15).min(300);
                                        stab.fit_mode = ZoomFitMode::Custom;
                                    }
                                    if toolbar_icon_btn(ui, icons::MINUS, false, true, &p, false, "Zoom out right pane").clicked() {
                                        stab.zoom_percent = stab.zoom_percent.saturating_sub(15).max(30);
                                        stab.fit_mode = ZoomFitMode::Custom;
                                    }
                                });
                            });
                        });

                    let avail_w = (ui.available_width() - 32.0).max(200.0);
                    if stab.fit_mode == ZoomFitMode::FitWidth {
                        if let Some((pw, ph)) = stab.page_sizes.get(stab.current_page) {
                            let ref_w = if stab.rotation_deg % 180 == 90 { *ph } else { *pw };
                            let raw = ((avail_w / ref_w.max(100.0)) * 100.0).clamp(35.0, 200.0);
                            stab.zoom_percent = (((raw / 5.0).round() as u32) * 5).clamp(35, 200);
                        }
                    }
                    let scale = stab.zoom_percent as f32 / 100.0;
                    let scroll_target = stab.scroll_to_page.take();
                    let mut split_queued = 0usize;
                    let mut split_visible_pg: Option<usize> = None;
                    let mut dummy_drag = ActiveDrag::None;
                    let mut dummy_lp = LongPressTracker::default();
                    let mut dummy_cm = ContextMenuState::default();
                    let mut dummy_rw = RadialWheelState::default();
                    let mut dummy_ev = Vec::new();

                    egui::ScrollArea::both()
                        .id_salt(("win11_split_scroll", stab.tab_id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(12.0);
                                for pg_idx in 0..stab.page_sizes.len() {
                                    let (is_c, _) = render_one_page_widget(
                                        ctx,
                                        ui,
                                        stab,
                                        pg_idx,
                                        scale,
                                        ppp,
                                        tint_mode,
                                        trim_margins,
                                        Tool::Select,
                                        &self.prefs,
                                        &p,
                                        self.gpu_renderer.as_ref(),
                                        &mut frame_gpu_slot,
                                        &self.worker,
                                        &self.read_aloud_state,
                                        &mut dummy_drag,
                                        &mut dummy_lp,
                                        &mut dummy_cm,
                                        &mut dummy_rw,
                                        &mut split_queued,
                                        false,
                                        scroll_target,
                                        &mut dummy_ev,
                                    );
                                    if is_c {
                                        split_visible_pg = Some(pg_idx);
                                    }
                                    ui.add_space(14.0);
                                }
                            });
                        });
                    if let Some(pg) = split_visible_pg {
                        stab.current_page = pg;
                    }
                });
            if close_split {
                self.split_tab = None;
                self.persist_session_now();
            } else if swap_split {
                let prev_active = self.active_tab;
                self.active_tab = si;
                self.split_tab = Some(prev_active);
                self.persist_session_now();
            }
        }

        // Primary Central PDF Canvas Viewport
        let mut visible_center_page: Option<usize> = None;
        let mut central_viewport_rect = ctx.screen_rect();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.canvas_bg))
            .show(ctx, |ui| {
                central_viewport_rect = ui.max_rect();
                let avail_w = (ui.available_width() - 48.0).max(260.0);
                let ppp = ctx.pixels_per_point();

                let tab = &mut self.tabs[self.active_tab];
                if tab.fit_mode == ZoomFitMode::FitWidth && !self.pinch_active {
                    if let Some((pw, ph)) = tab.page_sizes.get(tab.current_page) {
                        let ref_w = if tab.rotation_deg % 180 == 90 { *ph } else { *pw };
                        let denom = if two_page_spread {
                            ref_w.max(100.0) * 2.0 + 4.0
                        } else {
                            ref_w.max(100.0)
                        };
                        let raw = ((avail_w / denom) * 100.0).clamp(35.0, 220.0);
                        let fitted = (((raw / 5.0).round() as u32) * 5).clamp(35, 220);
                        if fitted != tab.zoom_percent {
                            tab.zoom_percent = fitted;
                            tab.zoom_spring.snap(fitted as f32);
                        }
                    }
                }
                // Use silky spring-interpolated zoom scale (#23)!
                let scale = (tab.zoom_spring.value.clamp(25.0, 500.0)) / 100.0;
                let scroll_target = tab.scroll_to_page.take();

                let mut sa = egui::ScrollArea::both()
                    .id_salt(("win11_pdf_scroll", tab.tab_id))
                    .drag_to_scroll(false)
                    .auto_shrink([false, false]);
                if let Some(off) = tab.pending_scroll_offset.take() {
                    sa = sa.scroll_offset(off);
                }

                let mut queued_renders = 0usize;
                let scroll_out = sa.show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        let n_pages = tab.page_sizes.len();

                        if two_page_spread {
                            // Two-Page Spread Book View with Realistic Book-Spine Gutter (#22)!
                            let mut idx = 0usize;
                            while idx < n_pages {
                                let pair_has_right = idx + 1 < n_pages;
                                let (pw0, ph0) = tab.page_sizes[idx];
                                let w0 = (if tab.rotation_deg % 180 == 90 { ph0 } else { pw0 }) * scale;
                                let total_row_w = if pair_has_right {
                                    let (pw1, ph1) = tab.page_sizes[idx + 1];
                                    let w1 = (if tab.rotation_deg % 180 == 90 { ph1 } else { pw1 }) * scale;
                                    w0 + w1 + 2.0
                                } else {
                                    w0
                                };
                                let left_pad = ((ui.available_width() - total_row_w) * 0.5).max(8.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(left_pad);
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let (c_left, left_rect) = render_one_page_widget(
                                        ctx,
                                        ui,
                                        tab,
                                        idx,
                                        scale,
                                        ppp,
                                        tint_mode,
                                        trim_margins,
                                        active_tool,
                                        &self.prefs,
                                        &p,
                                        self.gpu_renderer.as_ref(),
                                        &mut frame_gpu_slot,
                                        &self.worker,
                                        &self.read_aloud_state,
                                        &mut self.active_drag,
                                        &mut self.long_press,
                                        &mut self.ctx_menu,
                                        &mut self.radial_wheel,
                                        &mut queued_renders,
                                        true,
                                        scroll_target,
                                        &mut reader_events,
                                    );
                                    if c_left {
                                        visible_center_page = Some(idx);
                                    }
                                    if pair_has_right {
                                        let (c_right, right_rect) = render_one_page_widget(
                                            ctx,
                                            ui,
                                            tab,
                                            idx + 1,
                                            scale,
                                            ppp,
                                            tint_mode,
                                            trim_margins,
                                            active_tool,
                                            &self.prefs,
                                            &p,
                                            self.gpu_renderer.as_ref(),
                                            &mut frame_gpu_slot,
                                            &self.worker,
                                            &self.read_aloud_state,
                                            &mut self.active_drag,
                                            &mut self.long_press,
                                            &mut self.ctx_menu,
                                            &mut self.radial_wheel,
                                            &mut queued_renders,
                                            true,
                                            scroll_target,
                                            &mut reader_events,
                                        );
                                        if c_right && visible_center_page.is_none() {
                                            visible_center_page = Some(idx + 1);
                                        }
                                        // Curved center book-spine gutter shading (#22)!
                                        paint_book_spine_gutter(ui.painter(), left_rect, right_rect, p.is_dark);
                                    }
                                });
                                ui.add_space(18.0);
                                idx += 2;
                            }
                        } else {
                            for page_idx in 0..n_pages {
                                let (is_c, _) = render_one_page_widget(
                                    ctx,
                                    ui,
                                    tab,
                                    page_idx,
                                    scale,
                                    ppp,
                                    tint_mode,
                                    trim_margins,
                                    active_tool,
                                    &self.prefs,
                                    &p,
                                    self.gpu_renderer.as_ref(),
                                    &mut frame_gpu_slot,
                                    &self.worker,
                                    &self.read_aloud_state,
                                    &mut self.active_drag,
                                    &mut self.long_press,
                                    &mut self.ctx_menu,
                                    &mut self.radial_wheel,
                                    &mut queued_renders,
                                    true,
                                    scroll_target,
                                    &mut reader_events,
                                );
                                if is_c {
                                    visible_center_page = Some(page_idx);
                                }
                                ui.add_space(18.0);
                            }
                        }
                        ui.add_space(92.0);
                    });
                });

                tab.scroll_offset = scroll_out.state.offset;

                // Power-Aware + Hardware-Adaptive Idle Page Prefetching (#10)!
                let (eff_ahead, eff_behind) = self
                    .hw_profile
                    .effective_prefetch(self.power_status, self.prefs.battery_saver_throttle);
                if queued_renders == 0 && (eff_ahead > 0 || eff_behind > 0) && !tab.page_sizes.is_empty() {
                    let cur = tab.current_page;
                    let total = tab.page_sizes.len();
                    let mut candidates: Vec<usize> = Vec::new();
                    for step in 1..=eff_ahead {
                        if cur + step < total {
                            candidates.push(cur + step);
                        }
                    }
                    for step in 1..=eff_behind {
                        if cur >= step {
                            candidates.push(cur - step);
                        }
                    }
                    let mut prefetched_this_frame = 0usize;
                    let rgen = self.worker.current_render_generation();
                    let use_gpu = self.gpu_renderer.is_some();
                    for pg_idx in candidates {
                        if prefetched_this_frame >= 2 {
                            break;
                        }
                        let (pw, ph) = tab.page_sizes[pg_idx];
                        let disp_w = if tab.rotation_deg % 180 == 90 { ph } else { pw };
                        let full_px = (disp_w * scale * ppp).clamp(180.0, 2048.0) as u32;
                        let width_bucket = ((full_px + 63) / 64) * 64;
                        let hidden_native: Vec<usize> = tab
                            .annotations
                            .iter()
                            .filter(|a| a.page_index == pg_idx && a.is_deleted)
                            .filter_map(|a| a.native_annot_index)
                            .collect();
                        let key = PageRenderKey {
                            page_index: pg_idx,
                            width_bucket,
                            rotation: tab.rotation_deg,
                            tint_mode: if use_gpu { PageTintMode::Light } else { tint_mode },
                            annot_rev: if use_gpu && hidden_native.is_empty() { 0 } else { tab.annot_rev },
                        };
                        let already_cached = if let Some(ref gpu) = self.gpu_renderer {
                            gpu.lock()
                                .map(|g| {
                                    g.has_page(&GpuTexKey {
                                        tab_id: tab.tab_id,
                                        page_index: pg_idx,
                                        width_bucket,
                                        rotation: tab.rotation_deg,
                                        tile: None,
                                        annot_rev: key.annot_rev,
                                    })
                                })
                                .unwrap_or(false)
                        } else {
                            tab.page_textures.contains(&key)
                        };
                        if !already_cached && !tab.in_flight_renders.contains(&key) {
                            let mult_hls: Vec<MultiplyHighlight> = if use_gpu {
                                Vec::new()
                            } else {
                                tab.annotations
                                    .iter()
                                    .filter(|a| a.page_index == pg_idx && !a.is_deleted)
                                    .filter_map(|a| match &a.kind {
                                        AnnotationKind::Highlight { quads, color, .. } => Some(MultiplyHighlight {
                                            quads: quads.clone(),
                                            freehand_points: Vec::new(),
                                            freehand_width: 0.0,
                                            color: *color,
                                        }),
                                        AnnotationKind::FreehandHighlight { points, color, width } => {
                                            Some(MultiplyHighlight {
                                                quads: Vec::new(),
                                                freehand_points: points.clone(),
                                                freehand_width: *width,
                                                color: *color,
                                            })
                                        }
                                        _ => None,
                                    })
                                    .collect()
                            };
                            tab.in_flight_renders.insert(key.clone());
                            self.worker.send(WorkerCmd::RenderPage {
                                tab_id: tab.tab_id,
                                key,
                                gen: rgen,
                                hidden_native_annots: hidden_native,
                                multiply_highlights: mult_hls,
                                want_chars: !tab.page_chars.contains_key(&pg_idx),
                                want_links: !tab.page_links.contains_key(&pg_idx),
                                want_forms: !tab.page_forms.contains_key(&pg_idx),
                                want_crop: !tab.page_crops.contains_key(&pg_idx),
                                is_prefetch: true,
                            });
                            prefetched_this_frame += 1;
                        }
                    }
                }
            });

        // Minimalist Reading Ruler / Focus Band Overlay (#24)
        if self.prefs.reading_ruler {
            draw_reading_ruler_overlay(
                ctx,
                central_viewport_rect,
                &mut self.reading_ruler_y,
                self.prefs.reading_ruler_height,
                self.prefs.reading_ruler_dim,
                &p,
            );
        }

        // Slim Overlay Scrollbar with Live Page-Thumbnail Scrubber (#28)
        if !self.zen_mode && self.split_tab.is_none() {
            let scrub = {
                let t = &self.tabs[self.active_tab];
                draw_thumbnail_scrubber_scrollbar(
                    ctx,
                    central_viewport_rect,
                    t.current_page,
                    t.page_sizes.len(),
                    &t.bookmarks,
                    &t.thumb_textures,
                    &p,
                )
            };
            if let Some(pg) = scrub.jump_to_page {
                self.tabs[self.active_tab].jump_to_page(pg, false);
            }
            if let Some(pg) = scrub.request_thumb {
                let t = &mut self.tabs[self.active_tab];
                if !t.in_flight_thumbs.contains(&pg) {
                    t.in_flight_thumbs.insert(pg);
                    self.worker.send(WorkerCmd::RenderThumb {
                        tab_id: t.tab_id,
                        page_index: pg,
                        rotation: t.rotation_deg,
                    });
                }
            }
        }

        if let Some(pg) = visible_center_page {
            let tab = &mut self.tabs[self.active_tab];
            if tab.current_page != pg {
                tab.current_page = pg;
                tab.page_jump_draft = (pg + 1).to_string();
                let path_str = tab.path.to_string_lossy().to_string();
                self.library.update_last_page(&path_str, pg);
            }
        }

        // Top-Center Floating Acrylic Read Aloud Bar
        if self.read_aloud_state.active {
            let mut ra_prev = false;
            let mut ra_toggle = false;
            let mut ra_next = false;
            let mut ra_stop = false;
            let mut ra_new_rate: Option<i32> = None;

            let is_playing = self.read_aloud_state.playing && !self.read_aloud_state.paused;
            let total_segs = self.read_aloud_state.segments.len();
            let cur_seg = self.read_aloud_state.cursor;
            let cur_rate = self.read_aloud_state.rate;
            let waiting_ocr = self.read_aloud_state.waiting_for_ocr.is_some();

            Area::new(Id::new("win11_read_aloud_bar"))
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, if self.fullscreen { 54.0 } else { 92.0 }))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(&p, 18, 12, 6).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(icon_text(icons::SPEAKER, 14.0, p.accent));
                            if waiting_ocr {
                                ui.label(
                                    RichText::new("Reading page text via Windows 11 OCR...")
                                        .size(12.0)
                                        .color(p.text_primary),
                                );
                            } else {
                                if toolbar_icon_btn(ui, icons::PREV_TRACK, false, cur_seg > 0, &p, false, "Previous").clicked() {
                                    ra_prev = true;
                                }
                                let pp_icon = if is_playing { icons::PAUSE } else { icons::PLAY };
                                if toolbar_icon_btn(ui, pp_icon, is_playing, total_segs > 0, &p, false, if is_playing { "Pause" } else { "Play" }).clicked() {
                                    ra_toggle = true;
                                }
                                if toolbar_icon_btn(ui, icons::NEXT_TRACK, false, cur_seg + 1 < total_segs, &p, false, "Next").clicked() {
                                    ra_next = true;
                                }
                                commandbar_divider(ui, &p, 18.0);
                                ui.label(
                                    RichText::new(format!("{}/{}", (cur_seg + 1).min(total_segs), total_segs))
                                        .size(12.0)
                                        .color(p.text_secondary),
                                );
                                commandbar_divider(ui, &p, 18.0);
                                for (lbl, r_val) in [("0.8×", -2), ("1×", 0), ("1.3×", 2), ("1.6×", 4)] {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(lbl)
                                                    .size(11.5)
                                                    .color(if cur_rate == r_val { p.accent_text } else { p.text_primary }),
                                            )
                                            .fill(if cur_rate == r_val { p.accent } else { Color32::TRANSPARENT })
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(10)),
                                        )
                                        .clicked()
                                    {
                                        ra_new_rate = Some(r_val);
                                    }
                                }
                            }
                            if toolbar_icon_btn(ui, icons::CANCEL, false, true, &p, false, "Stop Read Aloud").clicked() {
                                ra_stop = true;
                            }
                        });
                    });
                });

            if ra_stop {
                self.stop_read_aloud();
            } else if ra_prev && self.read_aloud_state.cursor > 0 {
                self.read_aloud_state.cursor -= 1;
                self.speak_current_segment();
            } else if ra_next && self.read_aloud_state.cursor + 1 < self.read_aloud_state.segments.len() {
                self.read_aloud_state.cursor += 1;
                self.speak_current_segment();
            } else if ra_toggle {
                if self.read_aloud_state.playing && !self.read_aloud_state.paused {
                    self.read_aloud.pause();
                    self.read_aloud_state.paused = true;
                } else if self.read_aloud_state.paused {
                    self.read_aloud.resume();
                    self.read_aloud_state.paused = false;
                } else {
                    self.speak_current_segment();
                }
            } else if let Some(nr) = ra_new_rate {
                self.read_aloud_state.rate = nr;
                self.read_aloud.set_rate(nr);
            }
        }

        // Floating Quick-Annotation Bar (hidden in Zen Mode #21!)
        if !self.zen_mode {
            draw_floating_annotation_bar(
                ctx,
                self.active_tool,
                &mut self.prefs,
                &mut self.palette_open,
                &mut self.floating_bar_offset,
                &p,
                &mut reader_events,
            );
        }

        // XP-Pen / Keyboard ('Q') Radial Quick-Wheel
        draw_radial_quick_wheel(
            ctx,
            &mut self.radial_wheel,
            self.active_tool,
            &self.prefs,
            &p,
            &mut reader_events,
        );

        // Tool-Switch Micro-Toast (0.8s glass badge #29)
        self.tool_toast.draw(ctx, &p);

        // Bottom-Right Floating Glassmorphic Mini-Status Capsule (`Page X / Y · Zoom · FitW · FitP`) (#27)
        let (cur_pg_now, zoom_pct, fit_mode, ext_changed, total_pages_now, ocr_busy) = {
            let t = &self.tabs[self.active_tab];
            (
                t.current_page,
                t.zoom_percent,
                t.fit_mode,
                t.external_change_detected,
                t.page_sizes.len(),
                t.ocr_in_flight.contains(&t.current_page),
            )
        };
        if !self.zen_mode {
            draw_floating_zoom_bar(
                ctx,
                cur_pg_now,
                total_pages_now,
                zoom_pct,
                fit_mode,
                &p,
                self.prefs.touch_mode,
                &mut reader_events,
            );
        }

        // Bottom-Left Sleek Status / Live File / OCR / Battery Saver / Study Timer Capsule (hidden in Zen Mode)
        let mut click_reload_live = false;
        let pen_live = pen_snapshot();
        if !self.zen_mode {
        Area::new(Id::new("win11_status_pill"))
            .anchor(Align2::LEFT_BOTTOM, Vec2::new(22.0, -18.0))
            .order(Order::Foreground)
            .show(ctx, |ui| {
                fluent_acrylic_frame(&p, 16, 12, 6).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ext_changed {
                            ui.label(icon_text(icons::BOLT, 12.0, p.danger));
                            ui.label(RichText::new("PDF changed on disk").size(12.0).strong().color(p.text_primary));
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Reload Live").size(11.5).color(p.accent_text))
                                        .fill(p.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                click_reload_live = true;
                            }
                        } else if pen_live.is_pen_active() {
                            let is_er = pen_live.wants_stylus_eraser(
                                self.prefs.stylus.barrel_button_erases && !self.prefs.stylus.barrel_opens_radial,
                            );
                            let (glyph, txt, col) = if is_er {
                                (icons::ERASER, "XP-Pen Eraser".to_string(), p.danger)
                            } else {
                                (
                                    icons::PEN_TIP,
                                    format!("XP-Pen · {}%", (pen_live.pressure * 100.0).round() as u32),
                                    p.accent,
                                )
                            };
                            ui.label(icon_text(glyph, 12.0, col));
                            ui.label(RichText::new(txt).size(12.0).color(p.text_primary));
                        } else if ocr_busy {
                            ui.label(icon_text(icons::OCR, 12.0, p.accent));
                            ui.label(RichText::new("Recognizing text (OCR)...").size(12.0).color(p.text_primary));
                        } else {
                            let txt = if self.status_msg.is_empty() {
                                format!("Live · {total_pages_now} pages")
                            } else {
                                self.status_msg.clone()
                            };
                            ui.label(icon_text(icons::BOLT, 12.0, p.accent));
                            ui.label(RichText::new(txt).size(12.0).color(p.text_primary));
                        }

                        if self.prefs.battery_saver_throttle && self.power_status.battery_saver {
                            commandbar_divider(ui, &p, 16.0);
                            ui.label(icon_text(icons::BATTERY, 12.0, p.indexed_green))
                                .on_hover_text("Battery Saver active — background prefetch & OCR paused");
                        }

                        if self.prefs.show_study_timer {
                            commandbar_divider(ui, &p, 16.0);
                            draw_study_timer_inline(ui, &mut self.study_timer, &p);
                        }
                    });
                });
            });
        }
        if click_reload_live {
            self.reload_active_live_file();
        }

        // Context-aware, Resizable & Editable Windows 11 Fluent Context Menu
        let has_sel = self.tabs[self.active_tab].text_selection.is_some();
        draw_context_menu(
            ctx,
            &mut self.ctx_menu,
            &mut self.context_config,
            has_sel,
            &p,
            self.prefs.touch_mode,
            &mut reader_events,
        );

        self.apply_reader_events(reader_events);
    }

    fn on_exit(&mut self) {
        log_info("Rust Pdf exiting cleanly");
        self.persist_session_now();
        for tab in &self.tabs {
            if tab.dirty {
                self.library
                    .save_recovery_snapshot(&tab.path.to_string_lossy(), &tab.annotations);
            }
        }
    }
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/AppIcon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    })
}

struct StartupArgs {
    pdfs: Vec<PathBuf>,
    page: Option<usize>,
    new_window: bool,
    sandbox_probe: Option<PathBuf>,
}

fn parse_startup_args() -> StartupArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = StartupArgs {
        pdfs: Vec::new(),
        page: None,
        new_window: false,
        sandbox_probe: None,
    };
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--pdf-sandbox-probe" && i + 1 < args.len() {
            out.sandbox_probe = Some(PathBuf::from(&args[i + 1]));
            i += 2;
            continue;
        }
        if args[i] == "--new-window" {
            out.new_window = true;
            i += 1;
            continue;
        }
        if args[i] == "--page" && i + 1 < args.len() {
            if let Ok(p) = args[i + 1].parse::<usize>() {
                out.page = Some(p.saturating_sub(1));
            }
            i += 2;
            continue;
        }
        let p = PathBuf::from(&args[i]);
        if p.exists() {
            out.pdfs.push(p);
        }
        i += 1;
    }
    out
}

fn main() -> eframe::Result<()> {
    let startup = parse_startup_args();

    // Isolated subprocess pre-flight PDFium crash sandbox (#1) — exits immediately without GUI!
    if let Some(probe_path) = startup.sandbox_probe {
        let code = run_sandbox_probe_child(&probe_path);
        std::process::exit(code);
    }

    init_stability_and_logging();
    set_windows_app_user_model_id();

    // Single-Instance Windows Named Pipe IPC (#6): forward Explorer multi-file opens to active window!
    if !startup.new_window && !startup.pdfs.is_empty() {
        if try_forward_to_existing_instance(&startup.pdfs, startup.page) {
            return Ok(());
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rust Pdf")
        .with_decorations(false)
        .with_inner_size([1200.0, 680.0])
        .with_min_inner_size([860.0, 520.0])
        .with_drag_and_drop(true);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_configuration(),
        ..Default::default()
    };

    eframe::run_native(
        "Rust Pdf",
        native_options,
        Box::new(move |cc| Ok(Box::new(PdfReaderApp::new(cc, startup.pdfs, startup.page)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use crate::models::{
        apply_pressure_curve, compute_text_snap_quads, rotate_pt_fwd, rotate_pt_inv,
        smooth_ink_stroke_weighted, PageNoteTemplate, ShapeKind,
    };
    use crate::pdf_engine::{
        bind_pdfium, compute_content_crop_box, extract_open_doc_char_boxes, inspect_pdf,
        render_open_doc_page, render_open_doc_page_with_meta, reorganize_pdf_pages,
        save_pdf_with_annotations, search_pdf_pages, InspectResult, PageOrganizerOp, PageTintMode,
    };

    /// PDFium's global init/shutdown is not thread-safe across parallel unit tests.
    static TEST_PDFIUM_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn v20_highlighter_underline_locked_text_snap_ocr_folders_and_organizer() {
        let _guard = TEST_PDFIUM_LOCK.lock().unwrap();
        let pdfium = bind_pdfium().expect("pdfium.dll must load");
        let tmp_dir = std::env::temp_dir().join("pdf_reader_rust_v20_test");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let pdf_path = tmp_dir.join("test_book.pdf");
        write_welcome_guide_pdf(&pdf_path).unwrap();

        // 1. Hardware RAM adaptive cache profile must scale cleanly
        let hw = HardwareCacheProfile::detect();
        assert!(hw.prefetch_ahead >= 1 && hw.texture_lru_pages >= 16);

        // 2. Text-snap, SDF non-overlapping highlights (incl. Black!), Sepia tint & Margin Auto-Crop!
        {
            let mut doc = pdfium.load_pdf_from_file(&pdf_path, None).unwrap();
            let chars = extract_open_doc_char_boxes(&doc, 0);
            assert!(chars.len() > 40);
            let p0 = PdfPt::new(chars[0].rect.x + 1.0, chars[0].rect.y + 4.0);
            let last_i = 60.min(chars.len() - 1);
            let p1 = PdfPt::new(chars[last_i].rect.x + 2.0, chars[last_i].rect.y + 4.0);
            let quads = compute_text_snap_quads(&chars, p0, p1);
            assert!(!quads.is_empty());

            let (plain, crop) = render_open_doc_page_with_meta(
                &mut doc,
                0,
                500,
                0,
                PageTintMode::Light,
                &[],
                &[],
                true,
            )
            .unwrap();
            assert!(crop.is_some(), "Margin auto-crop must detect white borders on guide PDF");
            assert!(compute_content_crop_box(&plain.rgba, plain.width, plain.height).is_some());

            // Non-overlapping SDF highlighter invariance
            let one_hl = MultiplyHighlight {
                quads: quads.clone(),
                freehand_points: Vec::new(),
                freehand_width: 0.0,
                color: Rgba::HL_RED,
            };
            let hl1 = render_open_doc_page(&mut doc, 0, 500, 0, false, &[], &[one_hl.clone()]).unwrap();
            let hl2 = render_open_doc_page(&mut doc, 0, 500, 0, false, &[], &[one_hl.clone(), one_hl]).unwrap();
            assert_eq!(hl1.rgba, hl2.rgba, "Overlapping highlights must never double-darken");

            // Black highlighter must also visibly tint on Light & Dark modes
            let blk_hl = MultiplyHighlight {
                quads: quads.clone(),
                freehand_points: Vec::new(),
                freehand_width: 0.0,
                color: Rgba::HL_BLACK,
            };
            let blk_res = render_open_doc_page(&mut doc, 0, 500, 0, false, &[], &[blk_hl]).unwrap();
            assert_ne!(plain.rgba, blk_res.rgba);

            // Warm Sepia reading tint
            let (sepia, _) = render_open_doc_page_with_meta(
                &mut doc,
                0,
                500,
                0,
                PageTintMode::Sepia { warmth_pct: 70 },
                &[],
                &[],
                false,
            )
            .unwrap();
            assert!(sepia.rgba[0] > sepia.rgba[2], "Sepia paper must be warmer than blue channel");
        }

        // 3. Locked Text-Snap Highlights & Underlines MUST NOT move when dragged!
        let mut hl_annot = Annotation {
            id: 100,
            page_index: 0,
            native_annot_index: None,
            is_new: true,
            is_modified: false,
            is_deleted: false,
            kind: AnnotationKind::Highlight {
                quads: vec![PdfRect::new(54.0, 60.0, 240.0, 18.0)],
                color: Rgba::HL_YELLOW,
                quoted_text: "Rust PDF Reader".into(),
            },
        };
        let orig_bounds = hl_annot.bounds();
        assert!(hl_annot.is_text_locked());
        hl_annot.move_by(50.0, 50.0);
        assert_eq!(hl_annot.bounds(), orig_bounds, "Text-snap highlight must stay locked to text!");

        let mut ul_annot = Annotation {
            id: 101,
            page_index: 0,
            native_annot_index: None,
            is_new: true,
            is_modified: false,
            is_deleted: false,
            kind: AnnotationKind::Underline {
                quads: vec![PdfRect::new(54.0, 90.0, 220.0, 14.0)],
                color: Rgba::RED_INK,
                thickness: 2.2,
                quoted_text: "Underline test".into(),
            },
        };
        assert!(ul_annot.is_text_locked());
        let ul_orig = ul_annot.bounds();
        ul_annot.move_by(30.0, 30.0);
        assert_eq!(ul_annot.bounds(), ul_orig, "Text-snap underline must stay locked to text!");
        ul_annot.set_color(Rgba::BLACK_PEN);
        assert_eq!(ul_annot.color(), Some(Rgba::BLACK_PEN));

        // 4. XP-Pen pressure curve & stabilizer smoothing
        assert!(apply_pressure_curve(0.5, 0.6) > apply_pressure_curve(0.5, 1.5));
        let (spts, sps) = smooth_ink_stroke_weighted(
            &[PdfPt::new(10.0, 10.0), PdfPt::new(40.0, 25.0), PdfPt::new(80.0, 15.0)],
            &[0.3, 0.8, 0.5],
            0.85,
        );
        assert_eq!(spts.len(), sps.len());
        assert!(spts.len() > 6);

        // 5. Save Highlight + Underline + Rich Shape + Rich FreeText -> reload -> delete permanently!
        let annots = vec![
            hl_annot,
            ul_annot,
            Annotation {
                id: 102,
                page_index: 0,
                native_annot_index: None,
                is_new: true,
                is_modified: false,
                is_deleted: false,
                kind: AnnotationKind::Shape {
                    kind: ShapeKind::Rectangle,
                    start: PdfPt::new(80.0, 200.0),
                    end: PdfPt::new(260.0, 260.0),
                    stroke: Rgba::RED_INK,
                    width: 2.5,
                    fill: Some(Rgba::new(220, 38, 38, 50)),
                    dashed: true,
                    opacity: 0.85,
                },
            },
            Annotation {
                id: 103,
                page_index: 0,
                native_annot_index: None,
                is_new: true,
                is_modified: false,
                is_deleted: false,
                kind: AnnotationKind::FreeText {
                    rect: PdfRect::new(80.0, 300.0, 200.0, 32.0),
                    text: "High-Yield Note".into(),
                    color: Rgba::BLUE_PEN,
                    font_size: 16.0,
                    bold: true,
                    italic: false,
                    font_family: TextFontFamily::Serif,
                    bg_color: Some(Rgba::new(255, 251, 224, 220)),
                },
            },
        ];
        let md = format_notes_markdown("Test Book", &pdf_path, &annots);
        assert!(md.contains("Rust PDF Reader") && md.contains("Underline test"));

        save_pdf_with_annotations(&pdfium, &pdf_path, &pdf_path, None, &annots).unwrap();
        let mut reloaded = match inspect_pdf(&pdfium, &pdf_path, None) {
            InspectResult::Loaded(info) => info,
            _ => panic!("Expected saved PDF to reopen cleanly"),
        };
        assert_eq!(reloaded.saved_annotations.len(), 4);
        for a in &mut reloaded.saved_annotations {
            a.is_deleted = true;
        }
        save_pdf_with_annotations(&pdfium, &pdf_path, &pdf_path, None, &reloaded.saved_annotations).unwrap();
        let after_del = match inspect_pdf(&pdfium, &pdf_path, None) {
            InspectResult::Loaded(info) => info,
            _ => panic!("Expected PDF to reopen after delete"),
        };
        assert_eq!(after_del.saved_annotations.len(), 0);

        // 6. Page Organizer: Insert Lined Note Page -> Move Page -> Delete Page!
        reorganize_pdf_pages(
            &pdfium,
            &pdf_path,
            None,
            &PageOrganizerOp::InsertNotePage {
                after_index: 0,
                template: PageNoteTemplate::Lined,
            },
        )
        .unwrap();
        let after_insert = match inspect_pdf(&pdfium, &pdf_path, None) {
            InspectResult::Loaded(info) => info,
            _ => panic!("Expected 4 pages after insert"),
        };
        assert_eq!(after_insert.page_sizes.len(), 4);
        reorganize_pdf_pages(&pdfium, &pdf_path, None, &PageOrganizerOp::MovePage { from: 1, to: 0 }).unwrap();
        reorganize_pdf_pages(&pdfium, &pdf_path, None, &PageOrganizerOp::DeletePage { page_index: 0 }).unwrap();
        let after_del_pg = match inspect_pdf(&pdfium, &pdf_path, None) {
            InspectResult::Loaded(info) => info,
            _ => panic!("Expected 3 pages after delete"),
        };
        assert_eq!(after_del_pg.page_sizes.len(), 3);

        // 7. Enhanced Windows 11 Neural OCR on BOTH Light AND Dark-Background inverted page!
        #[cfg(windows)]
        if crate::win_ocr_tts::has_ocr_engine() {
            let mut doc = pdfium.load_pdf_from_file(&pdf_path, None).unwrap();
            let dark_bmp = render_open_doc_page(&mut doc, 0, 1200, 0, true, &[], &[]).unwrap();
            let ocr_chars = crate::win_ocr_tts::run_win11_ocr(&crate::win_ocr_tts::OcrRequest {
                tab_id: 1,
                file_hash: String::new(),
                page_index: 0,
                page_w: 612.0,
                page_h: 792.0,
                rotation: 0,
                bmp_w: dark_bmp.width as u32,
                bmp_h: dark_bmp.height as u32,
                rgba: dark_bmp.rgba,
            });
            assert!(
                ocr_chars.len() > 30,
                "Enhanced OCR must recognize dark-background pages cleanly (got {} chars)",
                ocr_chars.len()
            );
        }

        // 8. Virtual Folders + Session Restore + Crash Recovery (live file stays untouched on disk!)
        let mut store = LibraryStore::open_in(tmp_dir.join("store"));
        store.upsert_opened(&pdf_path, "test_book", 3, 5000);
        let fid = store.create_folder("Medicine", Rgba::TEAL_INK).unwrap();
        let eid = store.entries[0].id.clone();
        store.set_entry_folder(&eid, Some(fid.clone()));
        assert_eq!(store.folder_name(store.entries[0].folder_id.as_deref()), Some("Medicine"));
        assert!(pdf_path.exists(), "Virtual folder move must never alter live file on disk");
        store.save_recovery_snapshot(&pdf_path.to_string_lossy(), &annots);
        assert!(store.load_recovery_snapshot(&pdf_path.to_string_lossy()).is_some());
        store.clear_recovery_snapshot(&pdf_path.to_string_lossy());
        assert!(store.load_recovery_snapshot(&pdf_path.to_string_lossy()).is_none());

        let hits = search_pdf_pages(&pdfium, &pdf_path, "OCR", &[]).unwrap();
        assert!(!hits.is_empty());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn v30_tiled_render_redaction_flatten_export_regex_ocr_cache_and_updater() {
        let _guard = TEST_PDFIUM_LOCK.lock().unwrap();
        use crate::features::{compute_sha256_hex, is_newer_semver, lookup_offline_dictionary};
        use crate::pdf_engine::{
            apply_permanent_redactions, export_selected_pages_pdf, flatten_pdf_annotations,
            render_open_doc_page_tile, render_sdf_highlight_mask, search_open_doc_page_advanced,
            strip_pdf_metadata,
        };

        let pdfium = bind_pdfium().expect("pdfium.dll must load");
        let tmp_dir = std::env::temp_dir().join("rust_pdf_v30_test");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let pdf_path = tmp_dir.join("v30_guide.pdf");
        write_welcome_guide_pdf(&pdf_path).unwrap();

        // 1. Tiled high-zoom rendering (#3) allocates ONLY tile-sized bitmaps and renders crisp pixels!
        {
            let mut doc = pdfium.load_pdf_from_file(&pdf_path, None).unwrap();
            let tile = render_open_doc_page_tile(&mut doc, 0, 2400, 0, (0, 0, 2, 2), &[]).unwrap();
            assert_eq!(tile.width, 1200);
            assert!(tile.height > 1000 && tile.height < 2000);
            assert_eq!(tile.rgba.len(), tile.width * tile.height * 4);
            // Verify actual non-white text pixels were rendered in the top-left tile!
            assert!(
                tile.rgba.chunks_exact(4).any(|px| px[0] < 120 && px[1] < 120 && px[2] < 120),
                "Top-left tile must contain rendered dark text pixels"
            );
            // Verify 90/180/270 rotated tile renders succeed cleanly too
            for rot in [90u16, 180, 270] {
                let rtile = render_open_doc_page_tile(&mut doc, 0, 1200, rot, (0, 0, 2, 2), &[]).unwrap();
                assert_eq!(rtile.width, 600);
            }

            // 2. Pure GPU SDF highlight mask (#8) produces non-empty alpha coverage!
            let hl = MultiplyHighlight {
                quads: vec![PdfRect::new(54.0, 50.0, 260.0, 24.0)],
                freehand_points: Vec::new(),
                freehand_width: 0.0,
                color: Rgba::HL_YELLOW,
            };
            let mask = render_sdf_highlight_mask(600, 780, 612.0, 792.0, 0, &[hl]);
            assert!(mask.rgba.chunks_exact(4).any(|px| px[3] > 20));

            // 3. Advanced Regex + Case-Sensitive + Whole-Word Search (#12)!
            let re_hits = search_open_doc_page_advanced(
                &doc,
                0,
                r"v\d+\.\d+",
                SearchOptions {
                    case_sensitive: false,
                    whole_word: false,
                    use_regex: true,
                },
            );
            assert!(!re_hits.is_empty(), "Regex search must match v3.0 in guide PDF");
            let case_miss = search_open_doc_page_advanced(
                &doc,
                0,
                "RUST PDF",
                SearchOptions {
                    case_sensitive: true,
                    whole_word: false,
                    use_regex: false,
                },
            );
            assert!(case_miss.is_empty(), "Case-sensitive search must respect casing");
        }

        // 4. Persistent tiny OCR disk cache round-trip (#11)!
        let cache = OcrDiskCache::open_in(tmp_dir.join("ocr_cache"));
        let fh = OcrDiskCache::file_fingerprint_hash(&pdf_path);
        assert_eq!(fh.len(), 16);
        let sample_chars = vec![CharBox {
            rect: PdfRect::new(10.0, 20.0, 8.0, 12.0),
            ch: 'A',
        }];
        cache.save(&fh, 0, 0, &sample_chars);
        let loaded_chars = cache.load(&fh, 0, 0).expect("OCR cache must persist and reload");
        assert_eq!(loaded_chars.len(), 1);
        assert_eq!(loaded_chars[0].ch, 'A');

        // 5. Export Annotated/Bookmarked Pages Only (#15)!
        let study_out = tmp_dir.join("study_only.pdf");
        let exported = export_selected_pages_pdf(&pdfium, &pdf_path, &study_out, None, &[0, 2], &[]).unwrap();
        assert_eq!(exported, 2);
        let study_info = match inspect_pdf(&pdfium, &study_out, None) {
            InspectResult::Loaded(i) => i,
            _ => panic!("Exported study PDF must open cleanly"),
        };
        assert_eq!(study_info.page_sizes.len(), 2);

        // 6. Flatten Annotations (#15) & Strip Metadata (#14)!
        let flat_out = tmp_dir.join("flattened.pdf");
        let flat_n = flatten_pdf_annotations(
            &pdfium,
            &pdf_path,
            &flat_out,
            None,
            &[Annotation {
                id: 500,
                page_index: 0,
                native_annot_index: None,
                is_new: true,
                is_modified: false,
                is_deleted: false,
                kind: AnnotationKind::Callout {
                    rect: PdfRect::new(120.0, 120.0, 180.0, 44.0),
                    anchor: PdfPt::new(80.0, 90.0),
                    text: "Key formula".into(),
                    color: Rgba::BLUE_PEN,
                    font_size: 13.0,
                    bg_color: None,
                },
            }],
            &[],
        )
        .unwrap();
        assert_eq!(flat_n, 3);

        let clean_out = tmp_dir.join("stripped.pdf");
        assert_eq!(strip_pdf_metadata(&pdfium, &pdf_path, &clean_out, None).unwrap(), 3);

        // 7. True Permanent Redaction (#14) — strips underlying text permanently!
        let red_path = tmp_dir.join("redacted.pdf");
        fs::copy(&pdf_path, &red_path).unwrap();
        let stripped_objs = apply_permanent_redactions(
            &pdfium,
            &red_path,
            &red_path,
            None,
            &[(0, PdfRect::new(0.0, 0.0, 612.0, 792.0))],
        )
        .unwrap();
        assert!(stripped_objs > 0, "Permanent redaction must remove underlying page objects");
        let red_doc = pdfium.load_pdf_from_file(&red_path, None).unwrap();
        let remaining_txt = red_doc.pages().get(0).unwrap().text().unwrap().all();
        assert!(
            remaining_txt.trim().is_empty(),
            "Redacted text must be 100% unextractable, got: '{remaining_txt}'"
        );

        // 8. Spring physics (#23), Offline Dictionary (#17), Semver & SHA-256 Auto-Updater (#18)!
        let mut sp = SpringValue::new(100.0);
        sp.target = 160.0;
        assert!(sp.step(0.016, 18.0, true));
        assert!(sp.value > 100.0 && sp.value < 160.0);
        assert!(lookup_offline_dictionary("homeostasis").is_some());
        assert!(is_newer_semver("v3.1.0", "3.0.0"));
        assert!(!is_newer_semver("v3.0.0", "3.0.0"));
        assert_eq!(
            compute_sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            compute_sha256_hex(b"rust-pdf"),
            "c59aa9d8d39da4a26c2c1cdba2f1c571b177de9c28b1ecf7b822a6c7545bdb65"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn rotation_coords_shape_snapping_and_undo_redo() {
        for rot in [0u16, 90, 180, 270] {
            let (fx, fy) = rotate_pt_fwd(123.5, 456.25, 612.0, 792.0, rot);
            let (ix, iy) = rotate_pt_inv(fx, fy, 612.0, 792.0, rot);
            assert!((ix - 123.5).abs() < 0.01);
            assert!((iy - 456.25).abs() < 0.01);
        }

        let end = crate::models::constrain_shape_end(
            ShapeKind::Rectangle,
            PdfPt::new(50.0, 50.0),
            PdfPt::new(150.0, 90.0),
            true,
        );
        assert_eq!(end, PdfPt::new(150.0, 150.0));

        let mut a = Annotation {
            id: 1,
            page_index: 0,
            native_annot_index: None,
            is_new: true,
            is_modified: false,
            is_deleted: false,
            kind: AnnotationKind::Shape {
                kind: ShapeKind::Rectangle,
                start: PdfPt::new(50.0, 50.0),
                end: PdfPt::new(150.0, 150.0),
                stroke: Rgba::RED_INK,
                width: 2.0,
                fill: None,
                dashed: false,
                opacity: 1.0,
            },
        };
        a.move_by(20.0, 10.0);
        assert_eq!(a.bounds().x, 70.0);
        assert_eq!(a.bounds().y, 60.0);
        a.resize_by(DragHandle::SouthEast, 30.0, 40.0);
        assert_eq!(a.bounds().w, 130.0);
        assert_eq!(a.bounds().h, 140.0);

        let mut stack = UndoStack::new(16);
        stack.record("Edit", &[a.clone()], &[]);
        a.is_deleted = true;
        let prev = stack.undo(&[a.clone()], &[]).unwrap();
        assert!(!prev.annotations[0].is_deleted);
        let redone = stack.redo(&prev.annotations, &[]).unwrap();
        assert!(redone.annotations[0].is_deleted);
    }
}
