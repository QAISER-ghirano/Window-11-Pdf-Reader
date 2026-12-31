use std::sync::Arc;

use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Pos2,
    Rect, RichText, Sense, Shadow, Stroke, Vec2, Visuals,
};

use crate::models::{AppTheme, MicaBackdrop, PalettePreset};

/// Genuine Windows 11 Segoe Fluent Icons (`SegoeIcons.ttf`) — every codepoint verified present.
#[allow(dead_code)]
pub mod icons {
    pub const HOME: &str = "\u{E80F}";
    pub const NAV_PANE: &str = "\u{E8FD}";
    pub const OPEN: &str = "\u{E8E5}";
    pub const SAVE: &str = "\u{E74E}";
    pub const SAVE_AS: &str = "\u{E792}";
    pub const PRINT: &str = "\u{E749}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const REDO: &str = "\u{E7A6}";
    pub const SEARCH: &str = "\u{E721}";
    pub const ROTATE: &str = "\u{E7AD}";
    pub const TWO_PAGE: &str = "\u{E89A}";
    pub const SPLIT_VIEW: &str = "\u{F57C}";
    pub const CROP: &str = "\u{E7A8}";
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const FULLSCREEN: &str = "\u{E740}";
    pub const EXIT_FULLSCREEN: &str = "\u{E73F}";
    pub const IMAGE: &str = "\u{EB9F}";
    pub const PIN: &str = "\u{E718}";
    pub const TRASH: &str = "\u{E74D}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const ADD: &str = "\u{E710}";
    pub const MINUS: &str = "\u{E738}";
    pub const CANCEL: &str = "\u{E711}";
    pub const CHECK: &str = "\u{E73E}";
    pub const LOCK: &str = "\u{E72E}";
    pub const UNLOCK: &str = "\u{E785}";
    pub const PAGE: &str = "\u{E8A5}";
    pub const LIBRARY: &str = "\u{E82D}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const FOLDER_ADD: &str = "\u{E8F4}";
    pub const BOOKMARK: &str = "\u{E734}";
    pub const MOON: &str = "\u{E708}";
    pub const SUN: &str = "\u{E706}";
    pub const EDIT: &str = "\u{E70F}";
    pub const TOUCH: &str = "\u{E815}";
    pub const HIGHLIGHT: &str = "\u{E7E6}";
    pub const UNDERLINE: &str = "\u{E8DC}";
    pub const PEN: &str = "\u{EE56}";
    pub const PEN_TIP: &str = "\u{E76D}";
    pub const SHAPES: &str = "\u{F158}";
    pub const SQUARE: &str = "\u{E739}";
    pub const CIRCLE: &str = "\u{EA3A}";
    pub const ARROW_RIGHT: &str = "\u{E72A}";
    pub const ERASER: &str = "\u{E75C}";
    pub const POINTER: &str = "\u{E8B0}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const NOTE: &str = "\u{E90A}";
    pub const ZOOM_IN: &str = "\u{E8A3}";
    pub const ZOOM_OUT: &str = "\u{E71F}";
    pub const FIT_WIDTH: &str = "\u{E9A6}";
    pub const FIT_PAGE: &str = "\u{E7C3}";
    pub const MORE: &str = "\u{E712}";
    pub const GRIP: &str = "\u{E76F}";
    pub const BOLT: &str = "\u{E945}";
    pub const SPEAKER: &str = "\u{E767}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const PREV_TRACK: &str = "\u{E892}";
    pub const NEXT_TRACK: &str = "\u{E893}";
    pub const COPY: &str = "\u{E8C8}";
    pub const TIMER: &str = "\u{E916}";
    pub const OPEN_NEW: &str = "\u{E8A7}";
    pub const OCR: &str = "\u{E8C1}";
    pub const EXPORT: &str = "\u{EDE1}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const EYE: &str = "\u{E7B3}";
    pub const EYE_OFF: &str = "\u{ED1A}";
    pub const REDACT: &str = "\u{F405}";
    pub const SHIELD: &str = "\u{E83D}";
    pub const COMMAND: &str = "\u{E756}";
    pub const RULER: &str = "\u{ED5E}";
    pub const SIGNATURE: &str = "\u{EE56}";
    pub const UPDATE: &str = "\u{E895}";
    pub const DIAGNOSTICS: &str = "\u{E9D9}";
    pub const CALLOUT: &str = "\u{E8BD}";
    pub const DEFINE: &str = "\u{E82D}";
    pub const BATTERY: &str = "\u{E83F}";
    pub const CAPTION_MIN: &str = "\u{E921}";
    pub const CAPTION_MAX: &str = "\u{E922}";
    pub const CAPTION_RESTORE: &str = "\u{E923}";
    pub const CAPTION_CLOSE: &str = "\u{E8BB}";
}

/// Pixel-faithful Windows 11 Fluent color palette (Light, Warm Sepia & Dark).
#[derive(Debug, Clone, Copy)]
pub struct FluentPalette {
    pub titlebar_strip: Color32,
    pub commandbar_bg: Color32,
    pub canvas_bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_preview_bg: Color32,
    pub control_bg: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub acrylic_bg: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub indexed_green: Color32,
    pub danger: Color32,
    pub is_dark: bool,
}

impl FluentPalette {
    pub fn for_theme(theme: AppTheme) -> Self {
        Self::for_theme_and_preset(theme, PalettePreset::CrystallineTeal, None, None)
    }

    /// Resolves authentic Windows 11 Fluent palette honoring live System Accent Sync (#20),
    /// curated presets (Crystalline Teal, Warm Paper, Midnight Slate, True OLED Black),
    /// and optional Book-Cover Ambient Backdrop Tinting (#25)!
    pub fn for_theme_and_preset(
        theme: AppTheme,
        preset: PalettePreset,
        system_accent: Option<Color32>,
        ambient_cover_tint: Option<[u8; 3]>,
    ) -> Self {
        let mut p = match theme {
            AppTheme::Light => Self {
                titlebar_strip: Color32::from_rgb(238, 238, 238),
                commandbar_bg: Color32::from_rgb(251, 251, 251),
                canvas_bg: Color32::from_rgb(245, 245, 245),
                sidebar_bg: Color32::from_rgb(250, 250, 250),
                card_bg: Color32::from_rgb(255, 255, 255),
                card_preview_bg: Color32::from_rgb(240, 241, 243),
                control_bg: Color32::from_rgb(255, 255, 255),
                control_hover: Color32::from_rgb(236, 236, 236),
                control_active: Color32::from_rgb(226, 226, 226),
                acrylic_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 242),
                border_subtle: Color32::from_rgb(229, 229, 229),
                border_strong: Color32::from_rgb(209, 209, 209),
                divider: Color32::from_rgb(220, 220, 220),
                text_primary: Color32::from_rgb(26, 26, 26),
                text_secondary: Color32::from_rgb(97, 97, 97),
                accent: Color32::from_rgb(0, 107, 118),
                accent_text: Color32::WHITE,
                indexed_green: Color32::from_rgb(21, 128, 61),
                danger: Color32::from_rgb(196, 43, 28),
                is_dark: false,
            },
            AppTheme::Sepia => Self {
                titlebar_strip: Color32::from_rgb(234, 224, 205),
                commandbar_bg: Color32::from_rgb(247, 240, 226),
                canvas_bg: Color32::from_rgb(238, 229, 211),
                sidebar_bg: Color32::from_rgb(244, 236, 221),
                card_bg: Color32::from_rgb(251, 246, 236),
                card_preview_bg: Color32::from_rgb(235, 226, 208),
                control_bg: Color32::from_rgb(250, 244, 233),
                control_hover: Color32::from_rgb(236, 226, 206),
                control_active: Color32::from_rgb(225, 213, 190),
                acrylic_bg: Color32::from_rgba_unmultiplied(249, 243, 231, 244),
                border_subtle: Color32::from_rgb(220, 209, 188),
                border_strong: Color32::from_rgb(198, 185, 162),
                divider: Color32::from_rgb(212, 200, 178),
                text_primary: Color32::from_rgb(48, 38, 26),
                text_secondary: Color32::from_rgb(112, 96, 76),
                accent: Color32::from_rgb(138, 86, 36),
                accent_text: Color32::WHITE,
                indexed_green: Color32::from_rgb(35, 122, 68),
                danger: Color32::from_rgb(180, 48, 34),
                is_dark: false,
            },
            AppTheme::Dark => Self {
                titlebar_strip: Color32::from_rgb(28, 28, 28),
                commandbar_bg: Color32::from_rgb(40, 40, 40),
                canvas_bg: Color32::from_rgb(31, 31, 31),
                sidebar_bg: Color32::from_rgb(37, 37, 37),
                card_bg: Color32::from_rgb(45, 45, 45),
                card_preview_bg: Color32::from_rgb(34, 34, 34),
                control_bg: Color32::from_rgb(51, 51, 51),
                control_hover: Color32::from_rgb(60, 60, 60),
                control_active: Color32::from_rgb(46, 46, 46),
                acrylic_bg: Color32::from_rgba_unmultiplied(38, 38, 38, 242),
                border_subtle: Color32::from_rgb(56, 56, 56),
                border_strong: Color32::from_rgb(74, 74, 74),
                divider: Color32::from_rgb(66, 66, 66),
                text_primary: Color32::from_rgb(243, 243, 243),
                text_secondary: Color32::from_rgb(168, 168, 168),
                accent: Color32::from_rgb(76, 230, 245),
                accent_text: Color32::from_rgb(15, 20, 24),
                indexed_green: Color32::from_rgb(21, 128, 61),
                danger: Color32::from_rgb(255, 153, 164),
                is_dark: true,
            },
        };

        // Apply curated aesthetic preset overrides (#20)
        match preset {
            PalettePreset::SystemAccent => {
                if let Some(sys) = system_accent {
                    let (acc, txt) = adapt_accent_contrast(sys, p.is_dark);
                    p.accent = acc;
                    p.accent_text = txt;
                }
            }
            PalettePreset::CrystallineTeal => {}
            PalettePreset::WarmPaper => {
                if !p.is_dark {
                    p.titlebar_strip = Color32::from_rgb(236, 229, 214);
                    p.commandbar_bg = Color32::from_rgb(249, 244, 234);
                    p.canvas_bg = Color32::from_rgb(242, 236, 223);
                    p.sidebar_bg = Color32::from_rgb(246, 240, 229);
                    p.card_bg = Color32::from_rgb(253, 250, 242);
                    p.accent = Color32::from_rgb(142, 84, 34);
                    p.accent_text = Color32::WHITE;
                } else {
                    p.accent = Color32::from_rgb(235, 186, 122);
                    p.accent_text = Color32::from_rgb(26, 20, 14);
                }
            }
            PalettePreset::MidnightSlate => {
                if p.is_dark {
                    p.titlebar_strip = Color32::from_rgb(18, 23, 34);
                    p.commandbar_bg = Color32::from_rgb(25, 32, 46);
                    p.canvas_bg = Color32::from_rgb(15, 20, 30);
                    p.sidebar_bg = Color32::from_rgb(22, 28, 41);
                    p.card_bg = Color32::from_rgb(31, 40, 56);
                    p.control_bg = Color32::from_rgb(37, 47, 66);
                    p.control_hover = Color32::from_rgb(47, 59, 82);
                    p.acrylic_bg = Color32::from_rgba_unmultiplied(24, 31, 45, 244);
                    p.border_subtle = Color32::from_rgb(48, 60, 82);
                    p.accent = Color32::from_rgb(96, 165, 250);
                    p.accent_text = Color32::from_rgb(12, 18, 28);
                } else {
                    p.canvas_bg = Color32::from_rgb(241, 245, 249);
                    p.accent = Color32::from_rgb(37, 99, 235);
                    p.accent_text = Color32::WHITE;
                }
            }
            PalettePreset::OledBlack => {
                if p.is_dark {
                    p.titlebar_strip = Color32::from_rgb(8, 8, 10);
                    p.commandbar_bg = Color32::from_rgb(14, 14, 16);
                    p.canvas_bg = Color32::from_rgb(0, 0, 0);
                    p.sidebar_bg = Color32::from_rgb(10, 10, 12);
                    p.card_bg = Color32::from_rgb(18, 18, 21);
                    p.card_preview_bg = Color32::from_rgb(10, 10, 12);
                    p.control_bg = Color32::from_rgb(24, 24, 28);
                    p.control_hover = Color32::from_rgb(36, 36, 42);
                    p.acrylic_bg = Color32::from_rgba_unmultiplied(16, 16, 19, 246);
                    p.border_subtle = Color32::from_rgb(34, 34, 40);
                    p.border_strong = Color32::from_rgb(54, 54, 62);
                    p.accent = Color32::from_rgb(56, 224, 238);
                    p.accent_text = Color32::from_rgb(6, 10, 12);
                }
            }
        }

        // Subtle Book-Cover Ambient Backdrop Tint (#25)
        if let Some(tint) = ambient_cover_tint {
            let weight = if p.is_dark { 0.045 } else { 0.035 };
            p.canvas_bg = crate::gpu_shader::blend_ambient_canvas(p.canvas_bg, tint, weight);
        }

        p
    }
}

fn adapt_accent_contrast(c: Color32, is_dark: bool) -> (Color32, Color32) {
    let r = c.r() as f32;
    let g = c.g() as f32;
    let b = c.b() as f32;
    let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    let adj = if is_dark && lum < 0.45 {
        // Gently lift dark accent colors so they pop cleanly on dark Fluent surfaces
        let boost = (0.58 - lum) * 255.0;
        Color32::from_rgb(
            (r + boost).min(255.0) as u8,
            (g + boost).min(255.0) as u8,
            (b + boost).min(255.0) as u8,
        )
    } else if !is_dark && lum > 0.68 {
        // Deepen very bright accents so white text stays WCAG-AA legible
        Color32::from_rgb((r * 0.72) as u8, (g * 0.72) as u8, (b * 0.72) as u8)
    } else {
        c
    };
    let final_lum = (0.299 * adj.r() as f32 + 0.587 * adj.g() as f32 + 0.114 * adj.b() as f32) / 255.0;
    let txt = if final_lum > 0.58 {
        Color32::from_rgb(16, 18, 22)
    } else {
        Color32::WHITE
    };
    (adj, txt)
}

/// Loads real Windows 11 Segoe UI + Georgia Serif + Consolas Mono + Segoe Fluent Icons into egui.
pub fn install_windows11_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    for path in [r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\SegUIVar.ttf"] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("segoe_ui".into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                fam.insert(0, "segoe_ui".into());
            }
            break;
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\georgia.ttf") {
        fonts
            .font_data
            .insert("georgia_serif".into(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.insert(
            FontFamily::Name("Serif".into()),
            vec!["georgia_serif".into(), "segoe_ui".into()],
        );
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas_mono".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "consolas_mono".into());
        }
    }

    for path in [r"C:\Windows\Fonts\SegoeIcons.ttf", r"C:\Windows\Fonts\segmdl2.ttf"] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("segoe_icons".into(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.insert(
                FontFamily::Name("FluentIcons".into()),
                vec!["segoe_icons".into()],
            );
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                fam.push("segoe_icons".into());
            }
            break;
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts
            .font_data
            .insert("segoe_sym".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.push("segoe_sym".into());
        }
    }

    ctx.set_fonts(fonts);
}

/// Applies authentic Windows 11 Fluent visuals honoring theme, preset & live Windows accent (#20).
pub fn apply_windows11_theme_with_palette(ctx: &egui::Context, theme: AppTheme, p: &FluentPalette, touch_mode: bool) {
    let mut visuals = match theme {
        AppTheme::Dark => Visuals::dark(),
        AppTheme::Light | AppTheme::Sepia => Visuals::light(),
    };

    visuals.panel_fill = p.canvas_bg;
    visuals.window_fill = p.card_bg;
    visuals.faint_bg_color = p.commandbar_bg;
    visuals.extreme_bg_color = p.control_bg;
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 100 } else { 28 }),
    };
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent_text);
    visuals.override_text_color = Some(p.text_primary);

    visuals.widgets.noninteractive.bg_fill = p.commandbar_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.commandbar_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    visuals.widgets.inactive.bg_fill = p.control_bg;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = p.control_hover;
    visuals.widgets.hovered.weak_bg_fill = p.control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = p.control_active;
    visuals.widgets.active.weak_bg_fill = p.control_active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    ctx.set_visuals(visuals);

    ctx.style_mut(|s| {
        s.spacing.button_padding = Vec2::new(
            if touch_mode { 11.0 } else { 8.0 },
            if touch_mode { 7.0 } else { 5.0 },
        );
        s.spacing.interact_size.y = if touch_mode { 36.0 } else { 28.0 };
        s.spacing.item_spacing = Vec2::new(
            if touch_mode { 6.0 } else { 4.0 },
            if touch_mode { 6.0 } else { 5.0 },
        );
        s.spacing.scroll.bar_width = if touch_mode { 11.0 } else { 7.0 };
        s.spacing.scroll.floating = true;

        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    });
}

/// Backward-compatible theme helper.
#[allow(dead_code)]
pub fn apply_windows11_theme(ctx: &egui::Context, theme: AppTheme, touch_mode: bool) {
    let p = FluentPalette::for_theme(theme);
    apply_windows11_theme_with_palette(ctx, theme, &p, touch_mode);
}

/// Applies true native Windows 11 Mica / Mica Alt / Acrylic backdrop + rounded corners via DWM (#19).
#[cfg(windows)]
pub fn apply_win11_dwm_chrome(hwnd_raw: isize, theme: AppTheme, backdrop: MicaBackdrop) {
    use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::Controls::MARGINS;

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = hwnd_raw as *mut core::ffi::c_void;
    let dark_mode: i32 = if theme == AppTheme::Dark { 1 } else { 0 };
    // DWMWA_SYSTEMBACKDROP_TYPE (38): 1=None, 2=MainWindow(Mica), 3=TransientWindow(Acrylic), 4=TabbedWindow(MicaAlt)
    let backdrop_type: i32 = match backdrop {
        MicaBackdrop::Off => 1,
        MicaBackdrop::Mica => 2,
        MicaBackdrop::Acrylic => 3,
        MicaBackdrop::MicaAlt => 4,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            20,
            &dark_mode as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let corner_round: i32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            33,
            &corner_round as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            38,
            &backdrop_type as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let margins = MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

#[cfg(not(windows))]
pub fn apply_win11_dwm_chrome(_hwnd_raw: isize, _theme: AppTheme, _backdrop: MicaBackdrop) {}

/// Soft multi-layered Windows 11 Fluent ambient elevation shadow around each PDF page (#22).
pub fn paint_page_elevation_shadow(painter: &egui::Painter, rect: Rect, is_dark: bool) {
    let layers: &[(f32, f32, u8, u8)] = if is_dark {
        &[
            (7.0, 9.0, 6, 36),
            (3.5, 4.5, 5, 52),
            (1.0, 1.5, 4, 68),
        ]
    } else {
        &[
            (8.0, 10.0, 6, 12),
            (4.0, 5.0, 5, 18),
            (1.2, 1.8, 4, 24),
        ]
    };
    for &(expand, dy, radius, alpha) in layers {
        let sr = rect.expand(expand).translate(Vec2::new(0.0, dy));
        painter.rect_filled(sr, CornerRadius::same(radius), Color32::from_black_alpha(alpha));
    }
}

/// Realistic multi-band curved book-spine gutter shading down the center crease in Two-Page Spread (#22).
pub fn paint_book_spine_gutter(painter: &egui::Painter, left_rect: Rect, right_rect: Rect, is_dark: bool) {
    let spine_w = (left_rect.width() * 0.045).clamp(14.0, 32.0);
    let max_alpha: f32 = if is_dark { 58.0 } else { 36.0 };
    let steps = 8usize;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        // Ease-in cubic shadow curve towards the physical spine crease
        let strength = ((1.0 - t0).powf(2.2) * max_alpha).round() as u8;
        let col = Color32::from_black_alpha(strength);
        let strip_l = Rect::from_min_max(
            Pos2::new(left_rect.right() - spine_w * t1, left_rect.top()),
            Pos2::new(left_rect.right() - spine_w * t0, left_rect.bottom()),
        );
        let strip_r = Rect::from_min_max(
            Pos2::new(right_rect.left() + spine_w * t0, right_rect.top()),
            Pos2::new(right_rect.left() + spine_w * t1, right_rect.bottom()),
        );
        painter.rect_filled(strip_l, CornerRadius::ZERO, col);
        painter.rect_filled(strip_r, CornerRadius::ZERO, col);
    }
}

pub fn extract_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(wh) = cc.window_handle() {
        if let RawWindowHandle::Win32(h) = wh.as_raw() {
            return h.hwnd.get();
        }
    }
    0
}

pub fn icon_text(glyph: &str, size: f32, color: Color32) -> RichText {
    RichText::new(glyph)
        .font(FontId::new(size, FontFamily::Name("FluentIcons".into())))
        .color(color)
}

pub fn load_app_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let bytes = include_bytes!("../assets/AppIcon.png");
    let ci = image::load_from_memory(bytes)
        .map(|img| {
            let rgba = img.to_rgba8();
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            )
        })
        .unwrap_or_else(|_| egui::ColorImage::new([4, 4], Color32::TRANSPARENT));
    ctx.load_texture("rust_pdf_reader_app_logo", ci, egui::TextureOptions::LINEAR)
}

pub fn paint_pdf_badge_icon(painter: &egui::Painter, rect: Rect) {
    let w = rect.width();
    let h = rect.height();
    let page = Rect::from_min_max(
        Pos2::new(rect.left() + w * 0.14, rect.top() + h * 0.06),
        Pos2::new(rect.right() - w * 0.14, rect.bottom() - h * 0.06),
    );
    painter.rect_filled(page, CornerRadius::same((w * 0.10).max(2.0) as u8), Color32::WHITE);
    painter.rect_stroke(
        page,
        CornerRadius::same((w * 0.10).max(2.0) as u8),
        Stroke::new(1.0_f32, Color32::from_rgb(205, 208, 214)),
        egui::StrokeKind::Inside,
    );

    let fold = w * 0.18;
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(page.right() - fold, page.top()), Vec2::splat(fold)),
        CornerRadius::same(1),
        Color32::from_rgb(232, 234, 238),
    );

    let line_col = Color32::from_rgb(214, 218, 224);
    for frac in [0.76_f32, 0.85_f32] {
        let y = rect.top() + h * frac;
        painter.line_segment(
            [Pos2::new(page.left() + w * 0.12, y), Pos2::new(page.right() - w * 0.14, y)],
            Stroke::new((h * 0.045).max(1.0), line_col),
        );
    }

    let banner = Rect::from_min_max(
        Pos2::new(rect.left() + w * 0.04, rect.top() + h * 0.36),
        Pos2::new(rect.right() - w * 0.04, rect.top() + h * 0.66),
    );
    painter.rect_filled(
        banner,
        CornerRadius::same((h * 0.08).max(2.0) as u8),
        Color32::from_rgb(217, 45, 32),
    );
    if w >= 22.0 {
        painter.text(
            banner.center(),
            Align2::CENTER_CENTER,
            "PDF",
            FontId::proportional((h * 0.21).max(7.0)),
            Color32::WHITE,
        );
    }
}

pub fn commandbar_divider(ui: &mut egui::Ui, p: &FluentPalette, height: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, height), Sense::hover());
    let x = r.center().x;
    ui.painter().line_segment(
        [Pos2::new(x, r.top() + 3.0), Pos2::new(x, r.bottom() - 3.0)],
        Stroke::new(1.0_f32, p.divider),
    );
}

pub fn toolbar_icon_btn(
    ui: &mut egui::Ui,
    glyph: &str,
    active: bool,
    enabled: bool,
    p: &FluentPalette,
    touch_mode: bool,
    tooltip: &str,
) -> egui::Response {
    let size = if touch_mode { Vec2::new(36.0, 34.0) } else { Vec2::new(29.0, 29.0) };
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let fill = if active {
        p.accent
    } else if enabled && resp.is_pointer_button_down_on() {
        p.control_active
    } else if enabled && resp.hovered() {
        p.control_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        p.text_secondary.gamma_multiply(0.45)
    } else if active {
        p.accent_text
    } else {
        p.text_primary
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(if touch_mode { 16.0 } else { 14.5 }, FontFamily::Name("FluentIcons".into())),
        fg,
    );
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn toolbar_chevron_btn(
    ui: &mut egui::Ui,
    enabled: bool,
    p: &FluentPalette,
    touch_mode: bool,
    tooltip: &str,
) -> egui::Response {
    let size = if touch_mode { Vec2::new(20.0, 34.0) } else { Vec2::new(14.0, 29.0) };
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(4), p.control_hover);
    }
    let fg = if enabled {
        p.text_secondary
    } else {
        p.text_secondary.gamma_multiply(0.4)
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icons::CHEVRON_DOWN,
        FontId::new(9.0, FontFamily::Name("FluentIcons".into())),
        fg,
    );
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn fluent_acrylic_frame(p: &FluentPalette, radius: u8, pad_x: i8, pad_y: i8) -> egui::Frame {
    egui::Frame::NONE
        .fill(p.acrylic_bg)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(Margin::symmetric(pad_x, pad_y))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 105 } else { 28 }),
        })
}

pub fn accent_pill_button(
    ui: &mut egui::Ui,
    glyph: &str,
    label: &str,
    p: &FluentPalette,
    touch_mode: bool,
) -> egui::Response {
    let h = if touch_mode { 40.0 } else { 35.0 };
    let mut job = egui::text::LayoutJob::default();
    if !glyph.is_empty() {
        job.append(
            glyph,
            0.0,
            egui::TextFormat {
                font_id: FontId::new(14.0, FontFamily::Name("FluentIcons".into())),
                color: p.accent_text,
                ..Default::default()
            },
        );
    }
    job.append(
        label,
        if glyph.is_empty() { 0.0 } else { 8.0 },
        egui::TextFormat {
            font_id: FontId::proportional(13.5),
            color: p.accent_text,
            ..Default::default()
        },
    );
    ui.add(
        egui::Button::new(job)
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(118.0, h)),
    )
}

pub fn handle_borderless_window_resize(ctx: &egui::Context, fullscreen: bool) {
    if fullscreen {
        return;
    }
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_max {
        return;
    }
    let rect = ctx.screen_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let m = 6.0;
    let left = pos.x <= rect.left() + m;
    let right = pos.x >= rect.right() - m;
    let top = pos.y <= rect.top() + m;
    let bottom = pos.y >= rect.bottom() - m;

    use egui::{CursorIcon, ResizeDirection, ViewportCommand};
    let dir = match (left, right, top, bottom) {
        (true, false, true, false) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe)),
        (false, true, true, false) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw)),
        (true, false, false, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw)),
        (false, true, false, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe)),
        (true, false, false, false) => Some((ResizeDirection::West, CursorIcon::ResizeHorizontal)),
        (false, true, false, false) => Some((ResizeDirection::East, CursorIcon::ResizeHorizontal)),
        (false, false, true, false) => Some((ResizeDirection::North, CursorIcon::ResizeVertical)),
        (false, false, false, true) => Some((ResizeDirection::South, CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}
