//! High-Value v3.0.0 Features:
//! - #13 Reusable Handwritten XP-Pen / Image Signature Library & Draw Pad
//! - #17 Inline Define / Translate Popover Worker (Online + Instant Offline Academic Dictionary)
//! - #18 Verified GitHub Releases SHA-256 Auto-Updater

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use sha2::{Digest, Sha256};

use crate::win11_style::{fluent_acrylic_frame, icon_text, icons, FluentPalette};
use crate::win_stability::{app_data_root, log_info, log_warn};

pub const CURRENT_APP_VERSION: &str = "3.0.0";
const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/QAISER-ghirano/Window-11-Pdf-Reader/releases/latest";

// =========================================================================
// 1. REUSABLE XP-PEN / IMAGE SIGNATURE LIBRARY (#13)
// =========================================================================

#[derive(Clone)]
pub struct SavedSignature {
    pub name: String,
    pub path: PathBuf,
    pub png_bytes: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
}

#[derive(Default)]
pub struct SignaturePadState {
    pub open: bool,
    pub strokes: Vec<Vec<Pos2>>,
    pub active_stroke: Vec<Pos2>,
    pub pen_dark_blue: bool,
    pub name_draft: String,
    pub saved: Vec<SavedSignature>,
    pub loaded: bool,
}

impl SignaturePadState {
    pub fn signatures_dir() -> PathBuf {
        app_data_root().join("signatures")
    }

    pub fn reload(&mut self) {
        self.loaded = true;
        self.saved.clear();
        let dir = Self::signatures_dir();
        let _ = fs::create_dir_all(&dir);
        let Ok(rd) = fs::read_dir(&dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("png") {
                if let Ok(bytes) = fs::read(&p) {
                    if let Ok(img) = image::load_from_memory(&bytes) {
                        let name = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Signature".into());
                        self.saved.push(SavedSignature {
                            name,
                            path: p,
                            png_bytes: bytes,
                            width_px: img.width(),
                            height_px: img.height(),
                        });
                    }
                }
            }
        }
        self.saved.sort_by(|a, b| a.name.cmp(&b.name));
    }

    /// Rasterizes the drawn pad strokes into a crisp transparent PNG for permanent PDF stamping.
    pub fn rasterize_strokes_png(&self, canvas_size: Vec2) -> Option<(Vec<u8>, u32, u32)> {
        if self.strokes.is_empty() {
            return None;
        }
        let w = 640u32;
        let h = 220u32;
        let sx = w as f32 / canvas_size.x.max(1.0);
        let sy = h as f32 / canvas_size.y.max(1.0);
        let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 0]));
        let ink = if self.pen_dark_blue {
            [18u8, 52, 138, 255]
        } else {
            [20u8, 22, 28, 255]
        };

        let draw_disc = |img: &mut image::RgbaImage, cx: f32, cy: f32, r: f32| {
            let x0 = (cx - r - 1.0).floor().max(0.0) as u32;
            let y0 = (cy - r - 1.0).floor().max(0.0) as u32;
            let x1 = (cx + r + 1.0).ceil().min((w - 1) as f32) as u32;
            let y1 = (cy + r + 1.0).ceil().min((h - 1) as f32) as u32;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                    if d <= r + 0.8 {
                        let a = ((r + 0.8 - d) / 1.4).clamp(0.0, 1.0);
                        let dst = img.get_pixel_mut(px, py);
                        let new_a = (a * 255.0).round() as u8;
                        if new_a > dst[3] {
                            *dst = image::Rgba([ink[0], ink[1], ink[2], new_a]);
                        }
                    }
                }
            }
        };

        for stroke in &self.strokes {
            for seg in stroke.windows(2) {
                let ax = seg[0].x * sx;
                let ay = seg[0].y * sy;
                let bx = seg[1].x * sx;
                let by = seg[1].y * sy;
                let dist = (bx - ax).hypot(by - ay);
                let steps = (dist / 1.4).ceil().max(1.0) as usize;
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    draw_disc(&mut img, ax + (bx - ax) * t, ay + (by - ay) * t, 2.8);
                }
            }
        }

        let mut png_bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .ok()?;
        Some((png_bytes, w, h))
    }
}

pub enum SignatureAction {
    StampSignature {
        png_bytes: Vec<u8>,
        width_px: u32,
        height_px: u32,
    },
}

/// Interactive Windows 11 Signature Pad & Saved Signatures Picker (#13).
pub fn draw_signature_pad_window(
    ctx: &egui::Context,
    state: &mut SignaturePadState,
    sig_thumbs: &mut std::collections::HashMap<String, TextureHandle>,
    p: &FluentPalette,
) -> Option<SignatureAction> {
    if !state.open {
        return None;
    }
    if !state.loaded {
        state.reload();
    }

    let mut action = None;
    let mut win_open = true;
    let pad_size = Vec2::new(400.0, 138.0);

    egui::Window::new("Handwritten & Image Signatures")
        .open(&mut win_open)
        .resizable(false)
        .default_width(440.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Sign with your XP-Pen stylus or mouse below, or import a transparent PNG signature.")
                    .size(12.0)
                    .color(p.text_secondary),
            );
            ui.add_space(6.0);

            // Signature drawing canvas
            let (pad_rect, resp) = ui.allocate_exact_size(pad_size, Sense::drag());
            ui.painter()
                .rect_filled(pad_rect, CornerRadius::same(8), Color32::WHITE);
            ui.painter().rect_stroke(
                pad_rect,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, p.border_strong),
                egui::StrokeKind::Inside,
            );
            // Baseline guide
            let base_y = pad_rect.bottom() - 30.0;
            ui.painter().line_segment(
                [
                    Pos2::new(pad_rect.left() + 24.0, base_y),
                    Pos2::new(pad_rect.right() - 24.0, base_y),
                ],
                Stroke::new(1.0_f32, Color32::from_rgb(210, 215, 222)),
            );

            if resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let local = Pos2::new(
                        (pos.x - pad_rect.left()).clamp(0.0, pad_size.x),
                        (pos.y - pad_rect.top()).clamp(0.0, pad_size.y),
                    );
                    if state
                        .active_stroke
                        .last()
                        .map_or(true, |prev| prev.distance(local) > 1.5)
                    {
                        state.active_stroke.push(local);
                    }
                }
            }
            if resp.drag_stopped() && state.active_stroke.len() >= 2 {
                let finished = std::mem::take(&mut state.active_stroke);
                state.strokes.push(finished);
            }

            let ink_col = if state.pen_dark_blue {
                Color32::from_rgb(18, 52, 138)
            } else {
                Color32::from_rgb(20, 22, 28)
            };
            for stroke in &state.strokes {
                let pts: Vec<Pos2> = stroke
                    .iter()
                    .map(|pt| Pos2::new(pad_rect.left() + pt.x, pad_rect.top() + pt.y))
                    .collect();
                ui.painter().add(egui::Shape::line(pts, Stroke::new(2.4_f32, ink_col)));
            }
            if state.active_stroke.len() >= 2 {
                let pts: Vec<Pos2> = state
                    .active_stroke
                    .iter()
                    .map(|pt| Pos2::new(pad_rect.left() + pt.x, pad_rect.top() + pt.y))
                    .collect();
                ui.painter().add(egui::Shape::line(pts, Stroke::new(2.4_f32, ink_col)));
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.selectable_label(!state.pen_dark_blue, "Black Ink").clicked() {
                    state.pen_dark_blue = false;
                }
                if ui.selectable_label(state.pen_dark_blue, "Blue Ink").clicked() {
                    state.pen_dark_blue = true;
                }
                if ui.button("Clear").clicked() {
                    state.strokes.clear();
                    state.active_stroke.clear();
                }
                if ui.button("Import PNG...").clicked() {
                    if let Some(p_img) = rfd::FileDialog::new()
                        .set_title("Import Signature Image")
                        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                        .pick_file()
                    {
                        if let Ok(img) = image::open(&p_img) {
                            let rgba = img.to_rgba8();
                            let mut png = Vec::new();
                            let mut cur = std::io::Cursor::new(&mut png);
                            if image::DynamicImage::ImageRgba8(rgba)
                                .write_to(&mut cur, image::ImageFormat::Png)
                                .is_ok()
                            {
                                let name = p_img
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| "Imported".into());
                                let dest = SignaturePadState::signatures_dir().join(format!("{name}.png"));
                                let _ = fs::create_dir_all(SignaturePadState::signatures_dir());
                                let _ = fs::write(&dest, &png);
                                state.reload();
                            }
                        }
                    }
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [165.0, 26.0],
                    egui::TextEdit::singleline(&mut state.name_draft)
                        .hint_text("Name (e.g. My Signature)"),
                );
                let has_ink = !state.strokes.is_empty();
                if ui
                    .add_enabled(has_ink, egui::Button::new("Save to Library"))
                    .clicked()
                {
                    if let Some((png, _, _)) = state.rasterize_strokes_png(pad_size) {
                        let name = if state.name_draft.trim().is_empty() {
                            format!("Signature_{}", state.saved.len() + 1)
                        } else {
                            state.name_draft.trim().to_string()
                        };
                        let safe: String = name
                            .chars()
                            .map(|c| if c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
                            .collect();
                        let _ = fs::create_dir_all(SignaturePadState::signatures_dir());
                        let _ = fs::write(
                            SignaturePadState::signatures_dir().join(format!("{safe}.png")),
                            &png,
                        );
                        state.name_draft.clear();
                        state.reload();
                    }
                }
                if ui
                    .add_enabled(
                        has_ink,
                        egui::Button::new(RichText::new("Place on Page").color(p.accent_text))
                            .fill(p.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    if let Some((png, w, h)) = state.rasterize_strokes_png(pad_size) {
                        action = Some(SignatureAction::StampSignature {
                            png_bytes: png,
                            width_px: w,
                            height_px: h,
                        });
                        state.open = false;
                    }
                }
            });

            if !state.saved.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("Saved Signatures (click to stamp)").strong().size(12.0));
                let mut delete_path: Option<PathBuf> = None;
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    for sig in &state.saved {
                        let tex = sig_thumbs.entry(sig.name.clone()).or_insert_with(|| {
                            let ci = image::load_from_memory(&sig.png_bytes)
                                .map(|im| {
                                    let r = im.to_rgba8();
                                    egui::ColorImage::from_rgba_unmultiplied(
                                        [r.width() as usize, r.height() as usize],
                                        r.as_raw(),
                                    )
                                })
                                .unwrap_or_else(|_| egui::ColorImage::new([4, 4], Color32::TRANSPARENT));
                            ctx.load_texture(format!("sig_{}", sig.name), ci, egui::TextureOptions::LINEAR)
                        });
                        ui.horizontal(|ui| {
                            let (r, click) = ui.allocate_exact_size(Vec2::new(140.0, 42.0), Sense::click());
                            ui.painter().rect_filled(r, CornerRadius::same(5), Color32::WHITE);
                            ui.painter().image(
                                tex.id(),
                                r.shrink(3.0),
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            if click.clicked() {
                                action = Some(SignatureAction::StampSignature {
                                    png_bytes: sig.png_bytes.clone(),
                                    width_px: sig.width_px,
                                    height_px: sig.height_px,
                                });
                                state.open = false;
                            }
                            ui.label(RichText::new(&sig.name).size(12.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    delete_path = Some(sig.path.clone());
                                }
                            });
                        });
                    }
                });
                if let Some(dp) = delete_path {
                    let _ = fs::remove_file(dp);
                    state.reload();
                }
            }
        });

    if !win_open {
        state.open = false;
    }
    action
}

// =========================================================================
// 2. INLINE DEFINE / TRANSLATE POPOVER WORKER (#17)
// =========================================================================

#[derive(Debug, Clone)]
pub struct DefineResult {
    #[allow(dead_code)]
    pub word: String,
    pub phonetic: String,
    pub part_of_speech: String,
    pub definitions: Vec<String>,
    pub source: &'static str,
}

pub struct DefinePopoverState {
    pub open: bool,
    pub loading: bool,
    pub query_word: String,
    pub anchor: Pos2,
    pub result: Option<DefineResult>,
}

impl Default for DefinePopoverState {
    fn default() -> Self {
        Self {
            open: false,
            loading: false,
            query_word: String::new(),
            anchor: Pos2::new(200.0, 160.0),
            result: None,
        }
    }
}

pub struct DefineWorker {
    tx: Sender<String>,
    rx: Receiver<DefineResult>,
}

impl DefineWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (tx, req_rx) = mpsc::channel::<String>();
        let (rep_tx, rx) = mpsc::channel::<DefineResult>();
        std::thread::spawn(move || {
            while let Ok(raw) = req_rx.recv() {
                let word = clean_lookup_word(&raw);
                if word.is_empty() {
                    continue;
                }
                let res = lookup_online_dictionary(&word)
                    .or_else(|| lookup_offline_dictionary(&word))
                    .unwrap_or_else(|| DefineResult {
                        word: word.clone(),
                        phonetic: String::new(),
                        part_of_speech: String::new(),
                        definitions: vec![
                            "No local or online entry found. Click 'Web Translate' below to view full definitions or translations.".into(),
                        ],
                        source: "Fallback",
                    });
                let _ = rep_tx.send(res);
                repaint_ctx.request_repaint();
            }
        });
        Self { tx, rx }
    }

    pub fn lookup(&self, raw_selection: &str) {
        let _ = self.tx.send(raw_selection.to_string());
    }

    pub fn drain_replies(&self) -> Vec<DefineResult> {
        let mut out = Vec::new();
        while let Ok(r) = self.rx.try_recv() {
            out.push(r);
        }
        out
    }
}

pub fn clean_lookup_word(raw: &str) -> String {
    raw.split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphabetic() && c != '-')
        .to_lowercase()
}

fn lookup_online_dictionary(word: &str) -> Option<DefineResult> {
    let url = format!("https://api.dictionaryapi.dev/api/v2/entries/en/{word}");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout_read(Duration::from_secs(3))
        .build();
    let resp = agent
        .get(&url)
        .set("User-Agent", "RustPdfReader/3.0")
        .call()
        .ok()?;
    let body = resp.into_string().ok()?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let entry = v.as_array()?.first()?;
    let phonetic = entry
        .get("phonetic")
        .and_then(|s| s.as_str())
        .or_else(|| {
            entry
                .get("phonetics")
                .and_then(|a| a.as_array())
                .and_then(|arr| arr.iter().find_map(|p| p.get("text").and_then(|s| s.as_str())))
        })
        .unwrap_or("")
        .to_string();
    let meaning = entry.get("meanings")?.as_array()?.first()?;
    let pos = meaning
        .get("partOfSpeech")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let defs: Vec<String> = meaning
        .get("definitions")?
        .as_array()?
        .iter()
        .take(3)
        .filter_map(|d| d.get("definition").and_then(|s| s.as_str()).map(|s| s.to_string()))
        .collect();
    if defs.is_empty() {
        return None;
    }
    Some(DefineResult {
        word: word.to_string(),
        phonetic,
        part_of_speech: pos,
        definitions: defs,
        source: "Dictionary API",
    })
}

pub fn lookup_offline_dictionary(word: &str) -> Option<DefineResult> {
    const BUILTIN: &[(&str, &str, &str)] = &[
        ("algorithm", "noun", "A finite sequence of well-defined instructions used to solve a problem or perform a computation."),
        ("anemia", "noun", "A deficiency in the number of red blood cells or hemoglobin concentration, reducing oxygen transport."),
        ("apoptosis", "noun", "Programmed cell death occurring as a controlled part of an organism's growth or homeostasis."),
        ("asymptotic", "adjective", "Approaching a limiting value or curve arbitrarily closely as a variable tends toward infinity."),
        ("atrophy", "noun", "Partial or complete wasting away or decrease in size of a tissue, organ, or cell."),
        ("benign", "adjective", "Non-cancerous; lacking the ability to invade neighboring tissues or metastasize."),
        ("catalyst", "noun", "A substance that accelerates a chemical reaction without being consumed in the overall process."),
        ("chronic", "adjective", "Persisting for a long time or constantly recurring, especially of an illness or condition."),
        ("congenital", "adjective", "Present from birth, whether inherited genetically or acquired during fetal development."),
        ("corollary", "noun", "A proposition that follows directly and readily from a previously proved theorem."),
        ("deterministic", "adjective", "Producing the exact same output whenever given the same initial state and input."),
        ("differential", "adjective", "Relating to a systematic comparison distinguishing between two or more similar conditions or quantities."),
        ("edema", "noun", "Abnormal accumulation of excess fluid in the interstitial tissues or body cavities."),
        ("embolism", "noun", "Obstruction of a blood vessel by a traveling blood clot, air bubble, or fat globule."),
        ("empirical", "adjective", "Based on, concerned with, or verifiable by observation or experiment rather than pure theory."),
        ("entropy", "noun", "A measure of disorder, randomness, or unavailable thermal energy in a system."),
        ("etiology", "noun", "The cause, set of causes, or manner of causation of a disease or condition."),
        ("heuristic", "noun", "A practical problem-solving shortcut that yields a sufficient solution rapidly though not guaranteed optimal."),
        ("homeostasis", "noun", "The maintenance of a stable internal physiological environment despite external fluctuations."),
        ("hypertrophy", "noun", "Enlargement of an organ or tissue due to an increase in the size of its individual cells."),
        ("hypothesis", "noun", "A proposed explanation made on the basis of limited evidence as a starting point for investigation."),
        ("idiopathic", "adjective", "Arising spontaneously or from an obscure or unknown cause."),
        ("ischemia", "noun", "Inadequate blood supply to an organ or tissue, causing a shortage of oxygen and nutrients."),
        ("lemma", "noun", "A subsidiary or intermediate theorem proven as a stepping stone to a larger mathematical result."),
        ("malignant", "adjective", "Characterized by uncontrolled cell growth capable of invading adjacent tissue and metastasizing."),
        ("necrosis", "noun", "Unprogrammed death of body tissue resulting from injury, infection, or loss of blood supply."),
        ("orthogonal", "adjective", "Perpendicular (inner product zero) or statistically/conceptually independent."),
        ("paradigm", "noun", "A distinct set of concepts, patterns, or frameworks constituting a standard model in a discipline."),
        ("pathogenesis", "noun", "The biological mechanism by which a disease originates and develops."),
        ("prognosis", "noun", "The likely course and expected medical outcome of a disease or condition."),
        ("prophylaxis", "noun", "Action or medication taken in advance to prevent a disease or complication."),
        ("recursion", "noun", "A method of solving a problem where a function calls itself on smaller sub-instances."),
        ("stochastic", "adjective", "Having a random probability distribution or pattern analyzable statistically but not predicted precisely."),
        ("syndrome", "noun", "A recognizable group of symptoms and clinical signs that consistently occur together."),
        ("thrombosis", "noun", "Local coagulation or clotting of blood within a blood vessel, obstructing flow."),
    ];
    let w = word.to_lowercase();
    for (term, pos, def) in BUILTIN {
        if *term == w {
            return Some(DefineResult {
                word: w,
                phonetic: String::new(),
                part_of_speech: (*pos).to_string(),
                definitions: vec![(*def).to_string()],
                source: "Offline Dictionary",
            });
        }
    }
    None
}

/// Draws the sleek Fluent Acrylic Define / Translate popover right above the selected word (#17).
pub fn draw_define_popover(
    ctx: &egui::Context,
    pop: &mut DefinePopoverState,
    p: &FluentPalette,
) {
    if !pop.open {
        return;
    }
    let screen = ctx.screen_rect();
    let pos = Pos2::new(
        pop.anchor.x.clamp(12.0, (screen.right() - 340.0).max(12.0)),
        pop.anchor.y.clamp(68.0, (screen.bottom() - 220.0).max(68.0)),
    );

    let area = egui::Area::new(egui::Id::new("win11_define_popover"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, 12, 12, 10).show(ui, |ui| {
                ui.set_width(316.0);
                ui.horizontal(|ui| {
                    ui.label(icon_text(icons::LIBRARY, 14.0, p.accent));
                    ui.label(
                        RichText::new(&pop.query_word)
                            .strong()
                            .size(15.0)
                            .color(p.text_primary),
                    );
                    if let Some(res) = &pop.result {
                        if !res.phonetic.is_empty() {
                            ui.label(
                                RichText::new(&res.phonetic)
                                    .size(12.0)
                                    .color(p.text_secondary),
                            );
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(icon_text(icons::CANCEL, 11.0, p.text_secondary)).frame(false))
                            .clicked()
                        {
                            pop.open = false;
                        }
                    });
                });
                ui.add_space(4.0);
                if pop.loading {
                    ui.label(RichText::new("Looking up definition...").size(12.0).color(p.text_secondary));
                } else if let Some(res) = &pop.result {
                    if !res.part_of_speech.is_empty() {
                        ui.label(
                            RichText::new(&res.part_of_speech)
                                .italics()
                                .size(11.5)
                                .color(p.accent),
                        );
                    }
                    for (i, d) in res.definitions.iter().enumerate() {
                        ui.label(
                            RichText::new(format!("{}. {d}", i + 1))
                                .size(12.5)
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(res.source).size(10.5).color(p.text_secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Translate / Web").clicked() {
                                let url = format!(
                                    "https://translate.google.com/?sl=auto&tl=en&text={}",
                                    pop.query_word
                                );
                                crate::win_system::open_external_url(&url);
                            }
                        });
                    });
                }
            });
        });

    if ctx.input(|i| i.pointer.primary_pressed()) {
        if let Some(pp) = ctx.input(|i| i.pointer.interact_pos()) {
            if !area.response.rect.contains(pp) {
                pop.open = false;
            }
        }
    }
}

// =========================================================================
// 3. BUILT-IN VERIFIED SHA-256 GITHUB RELEASES AUTO-UPDATER (#18)
// =========================================================================

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available {
        version: String,
        #[allow(dead_code)]
        release_url: String,
        installer_url: String,
        sha256_url: Option<String>,
        #[allow(dead_code)]
        notes_preview: String,
    },
    Downloading {
        version: String,
    },
    ReadyToInstall {
        version: String,
        installer_path: PathBuf,
        sha256_verified: bool,
    },
    Error(String),
}

pub enum UpdateCmd {
    CheckNow,
    DownloadAndVerify {
        version: String,
        installer_url: String,
        sha256_url: Option<String>,
    },
}

pub struct UpdateWorker {
    tx: Sender<UpdateCmd>,
    rx: Receiver<UpdateStatus>,
}

impl UpdateWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (tx, cmd_rx) = mpsc::channel::<UpdateCmd>();
        let (rep_tx, rx) = mpsc::channel::<UpdateStatus>();

        std::thread::spawn(move || {
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    UpdateCmd::CheckNow => {
                        let _ = rep_tx.send(UpdateStatus::Checking);
                        repaint_ctx.request_repaint();
                        let st = check_github_latest_release();
                        let _ = rep_tx.send(st);
                        repaint_ctx.request_repaint();
                    }
                    UpdateCmd::DownloadAndVerify {
                        version,
                        installer_url,
                        sha256_url,
                    } => {
                        let _ = rep_tx.send(UpdateStatus::Downloading {
                            version: version.clone(),
                        });
                        repaint_ctx.request_repaint();
                        let st = download_and_verify_installer(
                            &version,
                            &installer_url,
                            sha256_url.as_deref(),
                        );
                        let _ = rep_tx.send(st);
                        repaint_ctx.request_repaint();
                    }
                }
            }
        });

        Self { tx, rx }
    }

    pub fn check_now(&self) {
        let _ = self.tx.send(UpdateCmd::CheckNow);
    }

    pub fn download_and_verify(
        &self,
        version: String,
        installer_url: String,
        sha256_url: Option<String>,
    ) {
        let _ = self.tx.send(UpdateCmd::DownloadAndVerify {
            version,
            installer_url,
            sha256_url,
        });
    }

    pub fn drain(&self) -> Vec<UpdateStatus> {
        let mut out = Vec::new();
        while let Ok(s) = self.rx.try_recv() {
            out.push(s);
        }
        out
    }
}

pub fn is_newer_semver(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32) {
        let clean = s.trim().trim_start_matches(['v', 'V']);
        let mut parts = clean.split('.');
        let maj = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let min = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let pat = parts
            .next()
            .and_then(|x| x.split('-').next())
            .and_then(|x| x.parse().ok())
            .unwrap_or(0);
        (maj, min, pat)
    };
    parse(candidate) > parse(current)
}

fn check_github_latest_release() -> UpdateStatus {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(6))
        .build();
    let resp = match agent
        .get(RELEASES_LATEST_API)
        .set("User-Agent", "RustPdfReader/3.0")
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(e) => return UpdateStatus::Error(format!("Update check failed: {e}")),
    };
    let Ok(text) = resp.into_string() else {
        return UpdateStatus::Error("Could not read GitHub release response.".into());
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return UpdateStatus::Error("Invalid GitHub release JSON.".into());
    };
    let tag = v
        .get("tag_name")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    if !is_newer_semver(&tag, CURRENT_APP_VERSION) {
        return UpdateStatus::UpToDate;
    }
    let release_url = v
        .get("html_url")
        .and_then(|s| s.as_str())
        .unwrap_or("https://github.com/QAISER-ghirano/Window-11-Pdf-Reader/releases/latest")
        .to_string();
    let notes_preview: String = v
        .get("body")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .chars()
        .take(260)
        .collect();

    let mut installer_url: Option<String> = None;
    let mut sha256_url: Option<String> = None;
    if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|s| s.as_str()).unwrap_or("");
            let dl = a
                .get("browser_download_url")
                .and_then(|s| s.as_str())
                .unwrap_or("");
            if name.ends_with(".exe") {
                installer_url = Some(dl.to_string());
            } else if name.ends_with(".sha256") {
                sha256_url = Some(dl.to_string());
            }
        }
    }

    match installer_url {
        Some(url) => UpdateStatus::Available {
            version: tag,
            release_url,
            installer_url: url,
            sha256_url,
            notes_preview,
        },
        None => UpdateStatus::UpToDate,
    }
}

fn download_and_verify_installer(
    version: &str,
    installer_url: &str,
    sha256_url: Option<&str>,
) -> UpdateStatus {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build();
    let dl_dir = std::env::temp_dir().join("RustPdfReaderUpdate");
    let _ = fs::create_dir_all(&dl_dir);
    let dest = dl_dir.join(format!("Rust.PDF.Reader.Setup.{version}.exe"));

    let resp = match agent
        .get(installer_url)
        .set("User-Agent", "RustPdfReader/3.0")
        .call()
    {
        Ok(r) => r,
        Err(e) => return UpdateStatus::Error(format!("Download failed: {e}")),
    };
    let mut bytes = Vec::new();
    if let Err(e) = resp.into_reader().read_to_end(&mut bytes) {
        return UpdateStatus::Error(format!("Could not read installer download: {e}"));
    }

    let computed_hex = compute_sha256_hex(&bytes);
    let mut sha256_verified = false;
    if let Some(surl) = sha256_url {
        if let Ok(sr) = agent.get(surl).set("User-Agent", "RustPdfReader/3.0").call() {
            if let Ok(stxt) = sr.into_string() {
                let expected = stxt
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if !expected.is_empty() {
                    if expected != computed_hex {
                        log_warn(format!(
                            "Auto-updater SHA-256 mismatch! expected={expected}, got={computed_hex}"
                        ));
                        return UpdateStatus::Error(
                            "SHA-256 checksum verification failed! Update aborted for your safety."
                                .into(),
                        );
                    }
                    sha256_verified = true;
                }
            }
        }
    }

    if let Err(e) = fs::write(&dest, &bytes) {
        return UpdateStatus::Error(format!("Could not save downloaded installer: {e}"));
    }
    log_info(format!(
        "Downloaded verified update {version} to {} (sha256_verified={sha256_verified})",
        dest.display()
    ));
    UpdateStatus::ReadyToInstall {
        version: version.to_string(),
        installer_path: dest,
        sha256_verified,
    }
}

pub fn compute_sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub fn launch_downloaded_installer(path: &PathBuf) -> Result<(), String> {
    std::process::Command::new(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not launch updater: {e}"))
}
