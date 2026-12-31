use egui::{Color32, Pos2, Rect};
use serde::{Deserialize, Serialize};

fn default_one() -> f32 {
    1.0
}

/// Active interaction / annotation tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tool {
    Select,
    Highlight1,
    Highlight2,
    Underline1,
    Pen1,
    Pen2,
    Eraser,
    Rectangle,
    Ellipse,
    Arrow,
    WriteText,
    StickyNote,
    Callout,
    Redact,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select / Pan",
            Tool::Highlight1 => "Highlighter 1",
            Tool::Highlight2 => "Highlighter 2",
            Tool::Underline1 => "Underline",
            Tool::Pen1 => "Pen 1",
            Tool::Pen2 => "Pen 2",
            Tool::Eraser => "Eraser",
            Tool::Rectangle => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Arrow",
            Tool::WriteText => "Write on PDF",
            Tool::StickyNote => "Sticky Note",
            Tool::Callout => "Callout Box",
            Tool::Redact => "Permanent Redact",
        }
    }

    pub const ALL: [Tool; 14] = [
        Tool::Select,
        Tool::Highlight1,
        Tool::Highlight2,
        Tool::Underline1,
        Tool::Pen1,
        Tool::Pen2,
        Tool::Eraser,
        Tool::Rectangle,
        Tool::Ellipse,
        Tool::Arrow,
        Tool::WriteText,
        Tool::StickyNote,
        Tool::Callout,
        Tool::Redact,
    ];

    pub const DEFAULT_SLOTS: [Tool; 9] = [
        Tool::Select,
        Tool::Highlight1,
        Tool::Underline1,
        Tool::Pen1,
        Tool::Pen2,
        Tool::Eraser,
        Tool::Rectangle,
        Tool::Arrow,
        Tool::WriteText,
    ];

    pub fn from_shortcut_digit(digit: u8, slots: &[Tool; 9]) -> Option<Tool> {
        if (1..=9).contains(&digit) {
            Some(slots[(digit - 1) as usize])
        } else {
            None
        }
    }
}

/// Whether a highlighter or underline snaps cleanly to PDF text lines or paints freehand strokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HighlighterMode {
    TextSnap,
    Freehand,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HighlighterPreset {
    pub color: Rgba,
    pub thickness: f32,
    pub mode: HighlighterMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UnderlinePreset {
    pub color: Rgba,
    pub thickness: f32,
    pub mode: HighlighterMode,
}

impl Default for UnderlinePreset {
    fn default() -> Self {
        Self {
            color: Rgba::RED_INK,
            thickness: 2.2,
            mode: HighlighterMode::TextSnap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PenPreset {
    pub color: Rgba,
    pub thickness: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Arrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextFontFamily {
    #[default]
    Sans,
    Serif,
    Mono,
}

impl TextFontFamily {
    pub fn label(self) -> &'static str {
        match self {
            TextFontFamily::Sans => "Segoe UI",
            TextFontFamily::Serif => "Serif",
            TextFontFamily::Mono => "Mono",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    Dark,
    Light,
    Sepia,
}

/// Curated Fluent palette presets including Live Windows 11 System Accent Sync & True OLED Black (#20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PalettePreset {
    #[default]
    SystemAccent,
    CrystallineTeal,
    WarmPaper,
    MidnightSlate,
    OledBlack,
}

impl PalettePreset {
    pub const ALL: [Self; 5] = [
        Self::SystemAccent,
        Self::CrystallineTeal,
        Self::WarmPaper,
        Self::MidnightSlate,
        Self::OledBlack,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SystemAccent => "Windows 11 Accent",
            Self::CrystallineTeal => "Crystalline Teal",
            Self::WarmPaper => "Warm Paper (Kindle)",
            Self::MidnightSlate => "Midnight Slate",
            Self::OledBlack => "True OLED Black",
        }
    }
}

/// Native Windows 11 DWM System Backdrop Material (#19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MicaBackdrop {
    #[default]
    MicaAlt,
    Mica,
    Acrylic,
    Off,
}

impl MicaBackdrop {
    pub const ALL: [Self; 4] = [Self::MicaAlt, Self::Mica, Self::Acrylic, Self::Off];
    pub fn label(self) -> &'static str {
        match self {
            Self::MicaAlt => "Mica Alt (Tabbed)",
            Self::Mica => "Mica",
            Self::Acrylic => "Acrylic",
            Self::Off => "Solid",
        }
    }
}

/// Advanced full-text search options (#12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
}

/// Critically damped spring interpolator for silky zoom & smooth scrolling (#23).
#[derive(Debug, Clone, Copy)]
pub struct SpringValue {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}

impl SpringValue {
    pub fn new(initial: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
        }
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    /// Steps spring forward by `dt` seconds; returns `true` while still animating.
    pub fn step(&mut self, dt: f32, stiffness: f32, enabled: bool) -> bool {
        if !enabled {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let diff = self.target - self.value;
        if diff.abs() < 0.08 && self.velocity.abs() < 0.25 {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        let omega = stiffness.clamp(8.0, 32.0);
        // Analytical critically damped spring step (unconditionally stable!)
        let x = self.value - self.target;
        let exp = (-omega * dt).exp();
        let new_x = (x + (self.velocity + omega * x) * dt) * exp;
        let new_v = (self.velocity - (self.velocity + omega * x) * omega * dt) * exp;
        self.value = self.target + new_x;
        self.velocity = new_v;
        true
    }
}

/// Interactive PDF AcroForm field model (#13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormFieldKind {
    Text,
    Checkbox,
    Radio,
    ComboBox,
    ListBox,
    Signature,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormFieldInfo {
    pub page_index: usize,
    pub annot_index: usize,
    pub name: String,
    pub kind: FormFieldKind,
    pub rect: PdfRect,
    pub text_value: String,
    pub checked: bool,
    pub options: Vec<String>,
    pub read_only: bool,
    pub modified: bool,
}

/// Extracted cryptographic PDF Digital Signature metadata (#13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigitalSignatureSummary {
    pub index: usize,
    pub reason: String,
    pub signing_date: String,
    pub permission: String,
    pub byte_len: usize,
}

/// User-selected theme preference including Windows 11 Auto Light/Dark Sync & Warm Sepia eye-care.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Auto,
    Light,
    Sepia,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Auto => "Auto (Windows)",
            ThemeMode::Light => "Light",
            ThemeMode::Sepia => "Sepia (Eye-Care)",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn resolve(self, windows_is_light: bool) -> AppTheme {
        match self {
            ThemeMode::Auto => {
                if windows_is_light {
                    AppTheme::Light
                } else {
                    AppTheme::Dark
                }
            }
            ThemeMode::Light => AppTheme::Light,
            ThemeMode::Sepia => AppTheme::Sepia,
            ThemeMode::Dark => AppTheme::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoomFitMode {
    Custom,
    FitWidth,
    FitPage,
}

/// Paper template when inserting a new note page via the Page Organizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageNoteTemplate {
    Blank,
    Lined,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragHandle {
    None,
    Move,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
    ArrowStart,
    ArrowEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn to_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }

    pub fn opaque(self) -> Color32 {
        Color32::from_rgb(self.r, self.g, self.b)
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn color_name(self) -> &'static str {
        if self.r < 60 && self.g < 60 && self.b < 65 {
            "Black"
        } else if self.r > 210 && self.g > 200 && self.b < 140 {
            "Yellow"
        } else if self.r > 195 && self.g < 120 && self.b < 130 {
            "Red"
        } else if self.r > 210 && self.g > 130 && self.b > 175 {
            "Pink"
        } else if self.g > 170 && self.r < 160 && self.b < 200 {
            "Green"
        } else if self.b > 190 && self.r < 160 {
            "Blue"
        } else if self.r > 210 && self.g > 140 && self.b < 150 {
            "Orange"
        } else if self.r > 140 && self.b > 190 {
            "Purple"
        } else if self.g > 120 && self.b > 120 && self.r < 80 {
            "Teal"
        } else {
            "Custom"
        }
    }

    // Soothing luminous pastel + bold highlighter palette (now includes Red, Emerald Green & Black!)
    pub const HL_YELLOW: Self = Self::new(255, 232, 92, 165);
    pub const HL_GREEN: Self = Self::new(130, 238, 174, 165);
    pub const HL_EMERALD: Self = Self::new(52, 211, 120, 170);
    pub const HL_RED: Self = Self::new(255, 102, 114, 175);
    pub const HL_PINK: Self = Self::new(255, 166, 214, 165);
    pub const HL_CYAN: Self = Self::new(128, 222, 255, 165);
    pub const HL_ORANGE: Self = Self::new(255, 184, 102, 170);
    pub const HL_PURPLE: Self = Self::new(204, 176, 255, 165);
    pub const HL_TEAL: Self = Self::new(72, 216, 206, 165);
    pub const HL_BLACK: Self = Self::new(28, 30, 36, 190);

    // Ink / Underline / Pen / Shape Palette
    pub const BLUE_PEN: Self = Self::new(0, 120, 212, 255);
    pub const BLACK_PEN: Self = Self::new(28, 30, 36, 255);
    pub const RED_INK: Self = Self::new(220, 38, 38, 255);
    pub const GREEN_INK: Self = Self::new(22, 163, 74, 255);
    pub const PURPLE_INK: Self = Self::new(124, 58, 237, 255);
    pub const ORANGE_NOTE: Self = Self::new(245, 158, 11, 255);
    pub const TEAL_INK: Self = Self::new(13, 148, 136, 255);
    pub const PINK_INK: Self = Self::new(219, 39, 119, 255);
    pub const YELLOW_INK: Self = Self::new(202, 138, 4, 255);
    pub const WHITE_INK: Self = Self::new(245, 247, 250, 255);

    pub const HIGHLIGHT_PALETTE: [Self; 10] = [
        Self::HL_YELLOW,
        Self::HL_GREEN,
        Self::HL_EMERALD,
        Self::HL_RED,
        Self::HL_PINK,
        Self::HL_CYAN,
        Self::HL_ORANGE,
        Self::HL_PURPLE,
        Self::HL_TEAL,
        Self::HL_BLACK,
    ];

    pub const PEN_PALETTE: [Self; 10] = [
        Self::BLACK_PEN,
        Self::RED_INK,
        Self::BLUE_PEN,
        Self::GREEN_INK,
        Self::ORANGE_NOTE,
        Self::PURPLE_INK,
        Self::TEAL_INK,
        Self::PINK_INK,
        Self::YELLOW_INK,
        Self::WHITE_INK,
    ];

    pub const FOLDER_PALETTE: [Self; 6] = [
        Self::BLUE_PEN,
        Self::TEAL_INK,
        Self::GREEN_INK,
        Self::ORANGE_NOTE,
        Self::RED_INK,
        Self::PURPLE_INK,
    ];
}

/// Point in unrotated PDF visual top-left point coordinates (72 pt = 1 inch).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PdfPt {
    pub x: f32,
    pub y: f32,
}

impl Default for PdfPt {
    fn default() -> Self {
        Self { x: 80.0, y: 120.0 }
    }
}

impl PdfPt {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn to_screen(self, origin: Pos2, scale: f32, page_w: f32, page_h: f32, rot: u16) -> Pos2 {
        let (rx, ry) = rotate_pt_fwd(self.x, self.y, page_w, page_h, rot);
        Pos2::new(origin.x + rx * scale, origin.y + ry * scale)
    }

    pub fn from_screen(pos: Pos2, origin: Pos2, scale: f32, page_w: f32, page_h: f32, rot: u16) -> Self {
        let rx = (pos.x - origin.x) / scale.max(0.01);
        let ry = (pos.y - origin.y) / scale.max(0.01);
        let (x, y) = rotate_pt_inv(rx, ry, page_w, page_h, rot);
        Self { x, y }
    }
}

pub fn rotate_pt_fwd(x: f32, y: f32, w: f32, h: f32, rot: u16) -> (f32, f32) {
    match rot % 360 {
        90 => (h - y, x),
        180 => (w - x, h - y),
        270 => (y, w - x),
        _ => (x, y),
    }
}

pub fn rotate_pt_inv(rx: f32, ry: f32, w: f32, h: f32, rot: u16) -> (f32, f32) {
    match rot % 360 {
        90 => (ry, h - rx),
        180 => (w - rx, h - ry),
        270 => (w - ry, rx),
        _ => (rx, ry),
    }
}

/// Axis-aligned rectangle in unrotated PDF top-left point coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PdfRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PdfRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_points(a: PdfPt, b: PdfPt) -> Self {
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let x1 = a.x.max(b.x);
        let y1 = a.y.max(b.y);
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(1.0),
            h: (y1 - y0).max(1.0),
        }
    }

    pub fn to_screen(self, origin: Pos2, scale: f32, page_w: f32, page_h: f32, rot: u16) -> Rect {
        let p0 = PdfPt::new(self.x, self.y).to_screen(origin, scale, page_w, page_h, rot);
        let p1 = PdfPt::new(self.x + self.w, self.y + self.h).to_screen(origin, scale, page_w, page_h, rot);
        Rect::from_two_pos(p0, p1)
    }

    pub fn union(self, other: Self) -> Self {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = (self.x + self.w).max(other.x + other.w);
        let y1 = (self.y + self.h).max(other.y + other.h);
        Self::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }

    pub fn contains(self, pt: PdfPt, margin: f32) -> bool {
        pt.x >= self.x - margin
            && pt.x <= self.x + self.w + margin
            && pt.y >= self.y - margin
            && pt.y <= self.y + self.h + margin
    }

    pub fn translated(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }

    pub fn resized(self, handle: DragHandle, dx: f32, dy: f32, min_dim: f32, keep_aspect: bool) -> Self {
        let left = self.x;
        let top = self.y;
        let right = self.x + self.w;
        let bottom = self.y + self.h;
        let aspect = if self.h > 1.0 { self.w / self.h } else { 1.0 };

        let mut r = match handle {
            DragHandle::Move => self.translated(dx, dy),
            DragHandle::NorthWest => {
                let nl = (left + dx).min(right - min_dim);
                let nt = (top + dy).min(bottom - min_dim);
                Self::new(nl, nt, right - nl, bottom - nt)
            }
            DragHandle::NorthEast => {
                let nr = (right + dx).max(left + min_dim);
                let nt = (top + dy).min(bottom - min_dim);
                Self::new(left, nt, nr - left, bottom - nt)
            }
            DragHandle::SouthWest => {
                let nl = (left + dx).min(right - min_dim);
                let nb = (bottom + dy).max(top + min_dim);
                Self::new(nl, top, right - nl, nb - top)
            }
            DragHandle::SouthEast => {
                let nr = (right + dx).max(left + min_dim);
                let nb = (bottom + dy).max(top + min_dim);
                Self::new(left, top, nr - left, nb - top)
            }
            _ => self,
        };

        if keep_aspect && !matches!(handle, DragHandle::Move | DragHandle::None) {
            r.h = (r.w / aspect).max(min_dim);
        }
        r
    }
}

/// Clickable internal jump link or external URL extracted from a PDF page.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkDest {
    InternalPage(usize),
    ExternalUrl(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageLink {
    pub rect: PdfRect,
    pub dest: LinkDest,
}

/// Cached character bounding box for Edge-style Text-Snap highlighting, underlining & copy!
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CharBox {
    pub rect: PdfRect,
    pub ch: char,
}

/// Extracts BOTH the selected text string AND crisp per-line bounding rectangles for a drag
/// from `start` to `end` over `chars`. Works identically on PDFium vector text AND Windows 11 OCR!
pub fn extract_selected_text(chars: &[CharBox], start: PdfPt, end: PdfPt) -> (String, Vec<PdfRect>) {
    if chars.is_empty() {
        return (String::new(), Vec::new());
    }
    let range = match (
        nearest_char_index(chars, start, 36.0),
        nearest_char_index(chars, end, 42.0),
    ) {
        (Some(i0), Some(i1)) => Some((i0.min(i1), i0.max(i1))),
        _ => {
            // If user started/ended slightly in the table cell or line margin, snap to all characters
            // crossed by the drag span (while leaving blank-area drags free for Freehand fallback!).
            let drag_len = (end.x - start.x).hypot(end.y - start.y);
            if drag_len >= 6.0 {
                let drag_rect = PdfRect::from_points(start, end);
                let mut first_hit: Option<usize> = None;
                let mut last_hit: Option<usize> = None;
                for (idx, cb) in chars.iter().enumerate() {
                    if cb.ch.is_control() || cb.rect.w < 0.2 || cb.rect.h < 0.5 {
                        continue;
                    }
                    let cx = cb.rect.x + cb.rect.w * 0.5;
                    let cy = cb.rect.y + cb.rect.h * 0.5;
                    if cx >= drag_rect.x - 4.0
                        && cx <= drag_rect.x + drag_rect.w + 4.0
                        && cy >= drag_rect.y - 6.0
                        && cy <= drag_rect.y + drag_rect.h + 6.0
                    {
                        if first_hit.is_none() {
                            first_hit = Some(idx);
                        }
                        last_hit = Some(idx);
                    }
                }
                first_hit.zip(last_hit)
            } else {
                None
            }
        }
    };
    let Some((lo, hi)) = range else {
        return (String::new(), Vec::new());
    };

    let mut text = String::new();
    let mut quads: Vec<PdfRect> = Vec::new();
    let mut prev_line_y: Option<f32> = None;

    for cb in &chars[lo..=hi] {
        if cb.ch == '\r' || cb.ch == '\n' {
            if !text.ends_with('\n') && !text.is_empty() {
                text.push('\n');
            }
            continue;
        }
        if cb.rect.w < 0.15 || cb.rect.h < 0.5 {
            if cb.ch.is_whitespace() && !text.ends_with(' ') && !text.ends_with('\n') {
                text.push(' ');
            }
            continue;
        }

        let cur_cy = cb.rect.y + cb.rect.h * 0.5;
        if let Some(last) = quads.last_mut() {
            let last_cy = last.y + last.h * 0.5;
            let same_line = (last_cy - cur_cy).abs() <= (last.h.max(cb.rect.h) * 0.72);
            let horiz_gap = cb.rect.x - (last.x + last.w);
            if same_line && horiz_gap > -last.h * 1.2 && horiz_gap < last.h * 4.5 {
                if horiz_gap > last.h * 0.22 && !text.ends_with(' ') && cb.ch != ' ' {
                    text.push(' ');
                }
                text.push(cb.ch);
                *last = last.union(cb.rect);
                prev_line_y = Some(cur_cy);
                continue;
            }
        }

        if let Some(py) = prev_line_y {
            if (cur_cy - py).abs() > cb.rect.h * 0.75 && !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
        }
        text.push(cb.ch);
        quads.push(cb.rect);
        prev_line_y = Some(cur_cy);
    }

    // Subtle breathing padding + clean vertical de-overlapping between adjacent lines
    for q in &mut quads {
        let pad_y = (q.h * 0.08).clamp(0.6, 1.8);
        q.y = (q.y - pad_y).max(0.0);
        q.h += pad_y * 2.0;
        let pad_x = (q.h * 0.14).clamp(1.2, 3.0);
        q.x = (q.x - pad_x).max(0.0);
        q.w += pad_x * 2.0;
    }
    for i in 1..quads.len() {
        let (left, right) = quads.split_at_mut(i);
        let prev = &mut left[i - 1];
        let cur = &mut right[0];
        let horiz_overlap = prev.x < cur.x + cur.w && cur.x < prev.x + prev.w;
        if horiz_overlap && cur.y > prev.y {
            let prev_bottom = prev.y + prev.h;
            let min_gap = 1.0_f32;
            if prev_bottom + min_gap > cur.y {
                let mid = (prev_bottom + cur.y) * 0.5;
                let new_prev_h = (mid - min_gap * 0.5 - prev.y).max(4.0);
                let new_cur_y = mid + min_gap * 0.5;
                let cur_bottom = cur.y + cur.h;
                prev.h = new_prev_h;
                if cur_bottom > new_cur_y + 4.0 {
                    cur.y = new_cur_y;
                    cur.h = cur_bottom - new_cur_y;
                }
            }
        }
    }
    (text.trim().to_string(), quads)
}

pub fn compute_text_snap_quads(chars: &[CharBox], start: PdfPt, end: PdfPt) -> Vec<PdfRect> {
    extract_selected_text(chars, start, end).1
}

/// Counts visible non-whitespace characters with real bounding boxes (used to detect scanned/watermark-only pages).
pub fn meaningful_char_count(chars: &[CharBox]) -> usize {
    chars
        .iter()
        .filter(|c| !c.ch.is_whitespace() && !c.ch.is_control() && c.rect.w > 0.5 && c.rect.h > 1.0)
        .count()
}

/// Returns fraction (`0.0..=1.0`) of page height spanned by native text characters.
/// Detects scanned pages that only contain a running header, footer, or watermark!
pub fn native_text_vertical_coverage(chars: &[CharBox], page_h: f32) -> f32 {
    if page_h <= 1.0 {
        return 1.0;
    }
    let mut min_y = f32::MAX;
    let mut max_y = 0.0_f32;
    let mut count = 0usize;
    for c in chars {
        if !c.ch.is_whitespace() && !c.ch.is_control() && c.rect.w > 0.5 && c.rect.h > 1.0 {
            min_y = min_y.min(c.rect.y);
            max_y = max_y.max(c.rect.y + c.rect.h);
            count += 1;
        }
    }
    if count == 0 || max_y <= min_y {
        return 0.0;
    }
    ((max_y - min_y) / page_h).clamp(0.0, 1.0)
}

/// Merges OCR boxes with sparse native PDFium boxes without creating duplicates in overlapping areas.
pub fn merge_native_and_ocr_chars(native: &[CharBox], ocr: Vec<CharBox>) -> Vec<CharBox> {
    if meaningful_char_count(native) < 6 {
        return ocr;
    }
    let mut merged = native.to_vec();
    for oc in ocr {
        let cx = oc.rect.x + oc.rect.w * 0.5;
        let cy = oc.rect.y + oc.rect.h * 0.5;
        let already_covered = native.iter().any(|nc| {
            !nc.ch.is_whitespace() && nc.rect.contains(PdfPt::new(cx, cy), 3.0)
        });
        if !already_covered {
            merged.push(oc);
        }
    }
    merged
}

fn nearest_char_index(chars: &[CharBox], pt: PdfPt, max_dist: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (idx, cb) in chars.iter().enumerate() {
        if cb.ch.is_control() || cb.rect.w < 0.1 || cb.rect.h < 0.5 {
            continue;
        }
        let cx = cb.rect.x + cb.rect.w * 0.5;
        let cy = cb.rect.y + cb.rect.h * 0.5;
        let dx = (pt.x - cx).abs();
        let dy = (pt.y - cy).abs();
        let dist = if cb.rect.contains(pt, 4.0) {
            0.0
        } else {
            dx + dy * 2.0
        };
        if dist <= max_dist {
            if best.map(|(_, bd)| dist < bd).unwrap_or(true) {
                best = Some((idx, dist));
            }
        }
    }
    best.map(|(i, _)| i)
}

/// Applies Shift-key snapping for squares, circles, and 45-degree arrows.
pub fn constrain_shape_end(kind: ShapeKind, start: PdfPt, raw_end: PdfPt, shift: bool) -> PdfPt {
    if !shift {
        return raw_end;
    }
    let dx = raw_end.x - start.x;
    let dy = raw_end.y - start.y;
    let adx = dx.abs();
    let ady = dy.abs();
    match kind {
        ShapeKind::Rectangle | ShapeKind::Ellipse => {
            let side = adx.max(ady);
            PdfPt::new(
                start.x + if dx < 0.0 { -side } else { side },
                start.y + if dy < 0.0 { -side } else { side },
            )
        }
        ShapeKind::Arrow => {
            if adx > ady * 2.4142 {
                PdfPt::new(raw_end.x, start.y)
            } else if ady > adx * 2.4142 {
                PdfPt::new(start.x, raw_end.y)
            } else {
                let side = adx.max(ady);
                PdfPt::new(
                    start.x + if dx < 0.0 { -side } else { side },
                    start.y + if dy < 0.0 { -side } else { side },
                )
            }
        }
    }
}

pub fn arrow_wings(start: PdfPt, end: PdfPt, head_len: f32) -> (PdfPt, PdfPt) {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return (end, end);
    }
    let ux = dx / len;
    let uy = dy / len;
    let angle = 0.48_f32;
    let (sin_a, cos_a) = angle.sin_cos();
    let bx = -ux * head_len;
    let by = -uy * head_len;
    let left = PdfPt::new(end.x + bx * cos_a - by * sin_a, end.y + bx * sin_a + by * cos_a);
    let right = PdfPt::new(end.x + bx * cos_a + by * sin_a, end.y - bx * sin_a + by * cos_a);
    (left, right)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnnotationKind {
    /// Multi-line text-snapped highlight quads (locked to text — never dislodges when dragged!).
    Highlight {
        quads: Vec<PdfRect>,
        color: Rgba,
        #[serde(default)]
        quoted_text: String,
    },
    /// Freehand translucent marker ribbon (used over diagrams/images or in Freehand mode).
    FreehandHighlight {
        points: Vec<PdfPt>,
        color: Rgba,
        width: f32,
    },
    /// Multi-line text-snapped underline hugging the baseline of selected text (locked to text!).
    Underline {
        quads: Vec<PdfRect>,
        color: Rgba,
        thickness: f32,
        #[serde(default)]
        quoted_text: String,
    },
    /// Freehand smooth underline stroke (supports Shift straight-line snap!).
    FreehandUnderline {
        points: Vec<PdfPt>,
        color: Rgba,
        thickness: f32,
    },
    Ink {
        points: Vec<PdfPt>,
        #[serde(default)]
        pressures: Vec<f32>,
        color: Rgba,
        width: f32,
    },
    Shape {
        kind: ShapeKind,
        start: PdfPt,
        end: PdfPt,
        stroke: Rgba,
        width: f32,
        #[serde(default)]
        fill: Option<Rgba>,
        #[serde(default)]
        dashed: bool,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    FreeText {
        rect: PdfRect,
        text: String,
        color: Rgba,
        font_size: f32,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        italic: bool,
        #[serde(default)]
        font_family: TextFontFamily,
        #[serde(default)]
        bg_color: Option<Rgba>,
    },
    StickyNote {
        pos: PdfPt,
        text: String,
        color: Rgba,
        #[serde(default)]
        expanded: bool,
    },
    /// Callout Text Box with draggable leader arrow pointing to diagrams/equations (#16).
    Callout {
        rect: PdfRect,
        anchor: PdfPt,
        text: String,
        color: Rgba,
        font_size: f32,
        #[serde(default)]
        bg_color: Option<Rgba>,
    },
    /// True Permanent Redaction mark — strips underlying text/objects when applied (#14).
    Redaction {
        rect: PdfRect,
        #[serde(default)]
        applied: bool,
    },
    ImageStamp {
        rect: PdfRect,
        width_px: u32,
        height_px: u32,
        png_bytes: Vec<u8>,
    },
    /// Existing annotation already saved in the PDF — hidden live on erase & permanently deleted on Save!
    SavedNative {
        subtype: String,
        rect: PdfRect,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u64,
    pub page_index: usize,
    pub native_annot_index: Option<usize>,
    pub is_new: bool,
    pub is_modified: bool,
    pub is_deleted: bool,
    pub kind: AnnotationKind,
}

impl Annotation {
    /// Text-snapped Highlights & Underlines stick permanently to their text lines and cannot be
    /// accidentally dragged away (use Eraser, right-click -> Delete, or Change Color instead!).
    pub fn is_text_locked(&self) -> bool {
        matches!(
            self.kind,
            AnnotationKind::Highlight { .. }
                | AnnotationKind::Underline { .. }
                | AnnotationKind::SavedNative { .. }
        )
    }

    pub fn color(&self) -> Option<Rgba> {
        match &self.kind {
            AnnotationKind::Highlight { color, .. }
            | AnnotationKind::FreehandHighlight { color, .. }
            | AnnotationKind::Underline { color, .. }
            | AnnotationKind::FreehandUnderline { color, .. }
            | AnnotationKind::Ink { color, .. }
            | AnnotationKind::FreeText { color, .. }
            | AnnotationKind::StickyNote { color, .. }
            | AnnotationKind::Callout { color, .. } => Some(*color),
            AnnotationKind::Shape { stroke, .. } => Some(*stroke),
            AnnotationKind::Redaction { .. } => Some(Rgba::BLACK_PEN),
            AnnotationKind::ImageStamp { .. } | AnnotationKind::SavedNative { .. } => None,
        }
    }

    pub fn set_color(&mut self, new_col: Rgba) {
        self.is_modified = true;
        match &mut self.kind {
            AnnotationKind::Highlight { color, .. } | AnnotationKind::FreehandHighlight { color, .. } => {
                *color = new_col;
            }
            AnnotationKind::Underline { color, .. }
            | AnnotationKind::FreehandUnderline { color, .. }
            | AnnotationKind::Ink { color, .. }
            | AnnotationKind::FreeText { color, .. }
            | AnnotationKind::StickyNote { color, .. }
            | AnnotationKind::Callout { color, .. } => {
                *color = new_col.with_alpha(255);
            }
            AnnotationKind::Shape { stroke, .. } => {
                *stroke = new_col.with_alpha(255);
            }
            AnnotationKind::Redaction { .. }
            | AnnotationKind::ImageStamp { .. }
            | AnnotationKind::SavedNative { .. } => {}
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match &self.kind {
            AnnotationKind::Highlight { .. } => "Highlight",
            AnnotationKind::FreehandHighlight { .. } => "Marker",
            AnnotationKind::Underline { .. } => "Underline",
            AnnotationKind::FreehandUnderline { .. } => "Underline",
            AnnotationKind::Ink { .. } => "Pen Ink",
            AnnotationKind::Shape { kind, .. } => match kind {
                ShapeKind::Rectangle => "Rectangle",
                ShapeKind::Ellipse => "Ellipse",
                ShapeKind::Arrow => "Arrow",
            },
            AnnotationKind::FreeText { .. } => "Text Box",
            AnnotationKind::StickyNote { .. } => "Sticky Note",
            AnnotationKind::Callout { .. } => "Callout",
            AnnotationKind::Redaction { .. } => "Redaction",
            AnnotationKind::ImageStamp { .. } => "Image",
            AnnotationKind::SavedNative { .. } => "Saved PDF",
        }
    }

    pub fn summary_text(&self) -> String {
        match &self.kind {
            AnnotationKind::Highlight { quoted_text, quads, .. } => {
                if !quoted_text.trim().is_empty() {
                    quoted_text.trim().to_string()
                } else {
                    format!("Highlighted text ({} line{})", quads.len(), if quads.len() == 1 { "" } else { "s" })
                }
            }
            AnnotationKind::Underline { quoted_text, quads, .. } => {
                if !quoted_text.trim().is_empty() {
                    quoted_text.trim().to_string()
                } else {
                    format!("Underlined text ({} line{})", quads.len(), if quads.len() == 1 { "" } else { "s" })
                }
            }
            AnnotationKind::FreeText { text, .. } => {
                if text.trim().is_empty() {
                    "(Empty text box)".into()
                } else {
                    text.trim().to_string()
                }
            }
            AnnotationKind::StickyNote { text, .. } => {
                if text.trim().is_empty() {
                    "Sticky note".into()
                } else {
                    text.trim().to_string()
                }
            }
            AnnotationKind::Callout { text, .. } => {
                if text.trim().is_empty() {
                    "Callout note".into()
                } else {
                    text.trim().to_string()
                }
            }
            AnnotationKind::Redaction { applied, .. } => {
                if *applied {
                    "Applied redaction".into()
                } else {
                    "Pending redaction (click Apply Redactions)".into()
                }
            }
            AnnotationKind::FreehandHighlight { .. } => "Freehand highlight stroke".into(),
            AnnotationKind::FreehandUnderline { .. } => "Freehand underline stroke".into(),
            AnnotationKind::Ink { .. } => "Handwritten pen stroke".into(),
            AnnotationKind::Shape { kind, .. } => format!("{kind:?} shape"),
            AnnotationKind::ImageStamp { width_px, height_px, .. } => {
                format!("Pasted image ({width_px}×{height_px})")
            }
            AnnotationKind::SavedNative { subtype, .. } => format!("Saved {subtype}"),
        }
    }

    pub fn bounds(&self) -> PdfRect {
        match &self.kind {
            AnnotationKind::Highlight { quads, .. } | AnnotationKind::Underline { quads, .. } => {
                let mut iter = quads.iter();
                let Some(first) = iter.next() else {
                    return PdfRect::new(0.0, 0.0, 1.0, 1.0);
                };
                iter.fold(*first, |acc, q| acc.union(*q))
            }
            AnnotationKind::FreehandHighlight { points, width, .. } => {
                let b = points_bounds(points);
                let half = width * 0.5;
                PdfRect::new(b.x - half, b.y - half, b.w + width, b.h + width)
            }
            AnnotationKind::FreehandUnderline { points, thickness, .. } => {
                let b = points_bounds(points);
                let half = thickness * 0.5 + 3.0;
                PdfRect::new(b.x - half, b.y - half, b.w + half * 2.0, b.h + half * 2.0)
            }
            AnnotationKind::Ink { points, .. } => points_bounds(points),
            AnnotationKind::Shape { start, end, .. } => PdfRect::from_points(*start, *end),
            AnnotationKind::FreeText { rect, .. } => *rect,
            AnnotationKind::StickyNote { pos, .. } => PdfRect::new(pos.x, pos.y, 26.0, 26.0),
            AnnotationKind::Callout { rect, .. } => *rect,
            AnnotationKind::Redaction { rect, .. } => *rect,
            AnnotationKind::ImageStamp { rect, .. } => *rect,
            AnnotationKind::SavedNative { rect, .. } => *rect,
        }
    }

    pub fn hit_test(&self, pt: PdfPt, tolerance: f32) -> bool {
        if self.is_deleted {
            return false;
        }
        match &self.kind {
            AnnotationKind::Highlight { quads, .. } | AnnotationKind::Underline { quads, .. } => {
                quads.iter().any(|q| q.contains(pt, tolerance))
            }
            AnnotationKind::FreehandHighlight { points, width, .. } => {
                hit_polyline(pt, points, tolerance.max(*width * 0.55))
            }
            AnnotationKind::FreehandUnderline { points, thickness, .. } => {
                hit_polyline(pt, points, tolerance.max(*thickness + 6.0))
            }
            AnnotationKind::Ink { points, width, .. } => {
                hit_polyline(pt, points, tolerance.max(*width + 5.0))
            }
            AnnotationKind::Shape {
                kind: ShapeKind::Arrow,
                start,
                end,
                ..
            } => dist_to_segment(pt, *start, *end) <= tolerance.max(9.0),
            _ => self.bounds().contains(pt, tolerance),
        }
    }

    pub fn hit_handle(&self, pt: PdfPt, handle_radius: f32) -> DragHandle {
        if self.is_deleted || self.is_text_locked() {
            return DragHandle::None;
        }
        if let AnnotationKind::Shape {
            kind: ShapeKind::Arrow,
            start,
            end,
            ..
        } = &self.kind
        {
            if (pt.x - start.x).hypot(pt.y - start.y) <= handle_radius {
                return DragHandle::ArrowStart;
            }
            if (pt.x - end.x).hypot(pt.y - end.y) <= handle_radius {
                return DragHandle::ArrowEnd;
            }
            if dist_to_segment(pt, *start, *end) <= handle_radius {
                return DragHandle::Move;
            }
            return DragHandle::None;
        }

        let b = self.bounds();
        let corners = [
            (DragHandle::NorthWest, PdfPt::new(b.x, b.y)),
            (DragHandle::NorthEast, PdfPt::new(b.x + b.w, b.y)),
            (DragHandle::SouthWest, PdfPt::new(b.x, b.y + b.h)),
            (DragHandle::SouthEast, PdfPt::new(b.x + b.w, b.y + b.h)),
        ];
        for (h, c) in corners {
            if (pt.x - c.x).hypot(pt.y - c.y) <= handle_radius {
                return h;
            }
        }
        if self.hit_test(pt, handle_radius * 0.6) {
            DragHandle::Move
        } else {
            DragHandle::None
        }
    }

    pub fn move_by(&mut self, dx: f32, dy: f32) {
        if self.is_text_locked() {
            return;
        }
        self.is_modified = true;
        match &mut self.kind {
            AnnotationKind::Highlight { .. }
            | AnnotationKind::Underline { .. }
            | AnnotationKind::SavedNative { .. } => {}
            AnnotationKind::FreehandHighlight { points, .. }
            | AnnotationKind::FreehandUnderline { points, .. }
            | AnnotationKind::Ink { points, .. } => {
                for p in points {
                    p.x += dx;
                    p.y += dy;
                }
            }
            AnnotationKind::Shape { start, end, .. } => {
                start.x += dx;
                start.y += dy;
                end.x += dx;
                end.y += dy;
            }
            AnnotationKind::FreeText { rect, .. } => *rect = rect.translated(dx, dy),
            AnnotationKind::StickyNote { pos, .. } => {
                pos.x += dx;
                pos.y += dy;
            }
            AnnotationKind::Callout { rect, anchor, .. } => {
                *rect = rect.translated(dx, dy);
                anchor.x += dx;
                anchor.y += dy;
            }
            AnnotationKind::Redaction { rect, .. } => *rect = rect.translated(dx, dy),
            AnnotationKind::ImageStamp { rect, .. } => *rect = rect.translated(dx, dy),
        }
    }

    pub fn resize_by(&mut self, handle: DragHandle, dx: f32, dy: f32) {
        if self.is_text_locked() {
            return;
        }
        self.is_modified = true;
        match &mut self.kind {
            AnnotationKind::Shape { kind, start, end, .. } => match *kind {
                ShapeKind::Arrow => match handle {
                    DragHandle::ArrowStart => {
                        start.x += dx;
                        start.y += dy;
                    }
                    DragHandle::ArrowEnd => {
                        end.x += dx;
                        end.y += dy;
                    }
                    DragHandle::Move => {
                        start.x += dx;
                        start.y += dy;
                        end.x += dx;
                        end.y += dy;
                    }
                    _ => {}
                },
                ShapeKind::Rectangle | ShapeKind::Ellipse => {
                    let r = PdfRect::from_points(*start, *end).resized(handle, dx, dy, 12.0, false);
                    *start = PdfPt::new(r.x, r.y);
                    *end = PdfPt::new(r.x + r.w, r.y + r.h);
                }
            },
            AnnotationKind::FreeText { rect, .. } => {
                *rect = rect.resized(handle, dx, dy, 40.0, false);
            }
            AnnotationKind::Callout { rect, anchor, .. } => {
                if handle == DragHandle::ArrowEnd {
                    anchor.x += dx;
                    anchor.y += dy;
                } else {
                    *rect = rect.resized(handle, dx, dy, 52.0, false);
                }
            }
            AnnotationKind::Redaction { rect, .. } => {
                *rect = rect.resized(handle, dx, dy, 12.0, false);
            }
            AnnotationKind::ImageStamp { rect, .. } => {
                *rect = rect.resized(handle, dx, dy, 24.0, true);
            }
            _ => {}
        }
    }
}

fn points_bounds(points: &[PdfPt]) -> PdfRect {
    if points.is_empty() {
        return PdfRect::new(0.0, 0.0, 1.0, 1.0);
    }
    let mut min_x = points[0].x;
    let mut min_y = points[0].y;
    let mut max_x = points[0].x;
    let mut max_y = points[0].y;
    for p in points {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    PdfRect::new(min_x, min_y, (max_x - min_x).max(4.0), (max_y - min_y).max(4.0))
}

fn hit_polyline(pt: PdfPt, points: &[PdfPt], tol: f32) -> bool {
    if points.len() == 1 {
        return (pt.x - points[0].x).hypot(pt.y - points[0].y) <= tol;
    }
    points.windows(2).any(|w| dist_to_segment(pt, w[0], w[1]) <= tol)
}

fn dist_to_segment(p: PdfPt, a: PdfPt, b: PdfPt) -> f32 {
    let vx = b.x - a.x;
    let vy = b.y - a.y;
    let wx = p.x - a.x;
    let wy = p.y - a.y;
    let c1 = wx * vx + wy * vy;
    if c1 <= 0.0 {
        return (p.x - a.x).hypot(p.y - a.y);
    }
    let c2 = vx * vx + vy * vy;
    if c2 <= c1 {
        return (p.x - b.x).hypot(p.y - b.y);
    }
    let t = c1 / c2;
    let proj_x = a.x + t * vx;
    let proj_y = a.y + t * vy;
    (p.x - proj_x).hypot(p.y - proj_y)
}

/// Editable Table-of-Contents / Color-Tagged Bookmark entry persisted per PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkEntry {
    pub id: u64,
    pub parent_id: Option<u64>,
    pub title: String,
    pub page_index: usize,
    pub depth: u32,
    #[serde(default)]
    pub color: Option<Rgba>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContextAction {
    HighlightYellow,
    HighlightGreen,
    UnderlineTool,
    WriteTextHere,
    AddStickyNote,
    PasteClipboardImage,
    RunOcrPage,
    SelectTool(Tool),
    ZoomIn,
    ZoomOut,
    QuickStamp(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMenuItem {
    pub id: u64,
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub action: ContextAction,
}

/// Resizable & editable right-click context menu configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextMenuConfig {
    pub width: f32,
    pub max_height: f32,
    pub font_size: f32,
    pub items: Vec<ContextMenuItem>,
}

impl Default for ContextMenuConfig {
    fn default() -> Self {
        Self {
            width: 262.0,
            max_height: 430.0,
            font_size: 13.5,
            items: vec![
                ContextMenuItem {
                    id: 1,
                    label: "Highlight Yellow".into(),
                    shortcut: "2".into(),
                    enabled: true,
                    action: ContextAction::HighlightYellow,
                },
                ContextMenuItem {
                    id: 2,
                    label: "Underline Text".into(),
                    shortcut: "3".into(),
                    enabled: true,
                    action: ContextAction::UnderlineTool,
                },
                ContextMenuItem {
                    id: 3,
                    label: "Write on PDF here".into(),
                    shortcut: "9".into(),
                    enabled: true,
                    action: ContextAction::WriteTextHere,
                },
                ContextMenuItem {
                    id: 4,
                    label: "Add Sticky Note".into(),
                    shortcut: "".into(),
                    enabled: true,
                    action: ContextAction::AddStickyNote,
                },
                ContextMenuItem {
                    id: 5,
                    label: "Paste Image from Clipboard".into(),
                    shortcut: "Ctrl+V".into(),
                    enabled: true,
                    action: ContextAction::PasteClipboardImage,
                },
                ContextMenuItem {
                    id: 6,
                    label: "Recognize Text (OCR Page)".into(),
                    shortcut: "".into(),
                    enabled: true,
                    action: ContextAction::RunOcrPage,
                },
                ContextMenuItem {
                    id: 7,
                    label: "Zoom In".into(),
                    shortcut: "Ctrl++".into(),
                    enabled: true,
                    action: ContextAction::ZoomIn,
                },
                ContextMenuItem {
                    id: 8,
                    label: "Zoom Out".into(),
                    shortcut: "Ctrl+-".into(),
                    enabled: true,
                    action: ContextAction::ZoomOut,
                },
            ],
        }
    }
}

/// Applies the user's XP-Pen pressure gamma curve (`curve < 1.0` = softer / lighter touch, `> 1.0` = firmer).
pub fn apply_pressure_curve(raw_pressure: f32, curve: f32) -> f32 {
    let p = raw_pressure.clamp(0.05, 1.0);
    p.powf(curve.clamp(0.4, 2.2)).clamp(0.08, 1.0)
}

/// Chaikin corner-cutting smoothing for natural XP-Pen / stylus handwriting, preserving pressure!
pub fn smooth_ink_stroke(points: &[PdfPt], pressures: &[f32]) -> (Vec<PdfPt>, Vec<f32>) {
    smooth_ink_stroke_weighted(points, pressures, 0.5)
}

/// Configurable handwriting stabilizer (`strength` in `0.0..=1.0`: 0 = raw, 0.5 = 1 Chaikin pass, 1.0 = weighted laplacian + 2 Chaikin passes).
pub fn smooth_ink_stroke_weighted(
    points: &[PdfPt],
    pressures: &[f32],
    strength: f32,
) -> (Vec<PdfPt>, Vec<f32>) {
    let ps_in: Vec<f32> = if pressures.len() == points.len() {
        pressures.to_vec()
    } else {
        vec![0.65; points.len()]
    };
    if points.len() < 3 || strength <= 0.05 {
        return (points.to_vec(), ps_in);
    }

    let mut cur_pts = points.to_vec();
    let mut cur_ps = ps_in;

    // Optional pre-smoothing moving average for higher stabilizer strength (great for neat cursive handwriting!)
    if strength >= 0.45 && cur_pts.len() >= 4 {
        let w = (strength - 0.35).clamp(0.0, 0.55);
        let mut avg_pts = cur_pts.clone();
        for i in 1..cur_pts.len() - 1 {
            let mx = (cur_pts[i - 1].x + cur_pts[i + 1].x) * 0.5;
            let my = (cur_pts[i - 1].y + cur_pts[i + 1].y) * 0.5;
            avg_pts[i] = PdfPt::new(
                cur_pts[i].x * (1.0 - w) + mx * w,
                cur_pts[i].y * (1.0 - w) + my * w,
            );
        }
        cur_pts = avg_pts;
    }

    let passes = if strength >= 0.78 { 2 } else { 1 };
    for _ in 0..passes {
        let mut out_pts = Vec::with_capacity(cur_pts.len() * 2);
        let mut out_ps = Vec::with_capacity(cur_pts.len() * 2);
        out_pts.push(cur_pts[0]);
        out_ps.push(cur_ps[0]);
        for i in 0..cur_pts.len() - 1 {
            let a = cur_pts[i];
            let b = cur_pts[i + 1];
            let pa = cur_ps[i];
            let pb = cur_ps[i + 1];
            out_pts.push(PdfPt::new(0.75 * a.x + 0.25 * b.x, 0.75 * a.y + 0.25 * b.y));
            out_ps.push(0.75 * pa + 0.25 * pb);
            out_pts.push(PdfPt::new(0.25 * a.x + 0.75 * b.x, 0.25 * a.y + 0.75 * b.y));
            out_ps.push(0.25 * pa + 0.75 * pb);
        }
        out_pts.push(*cur_pts.last().unwrap());
        out_ps.push(*cur_ps.last().unwrap());
        cur_pts = out_pts;
        cur_ps = out_ps;
    }

    (cur_pts, cur_ps)
}

/// XP-Pen / Windows Ink Stylus settings persisted in `prefs.json`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct StylusPrefs {
    pub pressure_sensitivity: bool,
    pub stylus_auto_ink: bool,
    pub barrel_button_erases: bool,
    pub barrel_opens_radial: bool,
    pub palm_rejection: bool,
    pub stroke_smoothing: bool,
    pub hover_cursor: bool,
    /// Gamma pressure feel: 0.5 = soft/bold with light touch, 1.0 = balanced, 1.8 = firm.
    pub pressure_curve: f32,
    /// Handwriting stabilizer strength (`0.0..=1.0`).
    pub stabilizer_strength: f32,
}

impl Default for StylusPrefs {
    fn default() -> Self {
        Self {
            pressure_sensitivity: true,
            stylus_auto_ink: true,
            barrel_button_erases: true,
            barrel_opens_radial: false,
            palm_rejection: true,
            stroke_smoothing: true,
            hover_cursor: true,
            pressure_curve: 1.0,
            stabilizer_strength: 0.5,
        }
    }
}

/// Persisted app preferences (theme mode, Mica backdrop, palette presets, reading ruler,
/// smooth springs, ambient tint, XP-Pen stylus, rich presets, shortcuts, auto-updater).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefs {
    pub theme: AppTheme,
    pub theme_mode: ThemeMode,
    pub palette_preset: PalettePreset,
    pub mica_backdrop: MicaBackdrop,
    pub invert_pages_in_dark: bool,
    pub sepia_warmth: f32,
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    pub touch_mode: bool,
    pub two_page_spread: bool,
    pub trim_margins: bool,
    pub show_progress_bar: bool,
    pub show_study_timer: bool,
    pub reading_ruler: bool,
    pub reading_ruler_height: f32,
    pub reading_ruler_dim: f32,
    pub ambient_cover_tint: bool,
    pub smooth_animations: bool,
    pub hide_all_annotations: bool,
    pub auto_check_updates: bool,
    pub battery_saver_throttle: bool,
    pub stylus: StylusPrefs,
    pub hl1: HighlighterPreset,
    pub hl2: HighlighterPreset,
    pub ul1: UnderlinePreset,
    pub pen1: PenPreset,
    pub pen2: PenPreset,
    pub shape_color: Rgba,
    pub shape_fill: Option<Rgba>,
    pub shape_dashed: bool,
    pub shape_opacity: f32,
    pub shape_width: f32,
    pub text_font: TextFontFamily,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_bg: Option<Rgba>,
    pub shortcut_slots: [Tool; 9],
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            theme: AppTheme::Light,
            theme_mode: ThemeMode::Auto,
            palette_preset: PalettePreset::SystemAccent,
            mica_backdrop: MicaBackdrop::MicaAlt,
            invert_pages_in_dark: false,
            sepia_warmth: 0.65,
            sidebar_width: 296.0,
            sidebar_open: false,
            touch_mode: false,
            two_page_spread: false,
            trim_margins: false,
            show_progress_bar: true,
            show_study_timer: false,
            reading_ruler: false,
            reading_ruler_height: 44.0,
            reading_ruler_dim: 0.34,
            ambient_cover_tint: true,
            smooth_animations: true,
            hide_all_annotations: false,
            auto_check_updates: true,
            battery_saver_throttle: true,
            stylus: StylusPrefs::default(),
            hl1: HighlighterPreset {
                color: Rgba::HL_YELLOW,
                thickness: 16.0,
                mode: HighlighterMode::TextSnap,
            },
            hl2: HighlighterPreset {
                color: Rgba::HL_GREEN,
                thickness: 16.0,
                mode: HighlighterMode::TextSnap,
            },
            ul1: UnderlinePreset::default(),
            pen1: PenPreset {
                color: Rgba::BLUE_PEN,
                thickness: 2.5,
            },
            pen2: PenPreset {
                color: Rgba::BLACK_PEN,
                thickness: 3.0,
            },
            shape_color: Rgba::RED_INK,
            shape_fill: None,
            shape_dashed: false,
            shape_opacity: 1.0,
            shape_width: 2.5,
            text_font: TextFontFamily::Sans,
            text_bold: false,
            text_italic: false,
            text_bg: None,
            shortcut_slots: Tool::DEFAULT_SLOTS,
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
