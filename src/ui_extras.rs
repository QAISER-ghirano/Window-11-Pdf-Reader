//! Compact Fluent UI Extras for Rust Pdf v3.0.0:
//! - Study / Pomodoro Focus Timer
//! - Customizable 1–9 Floating Bar Shortcuts Modal
//! - Structured Study Notes Markdown Exporter
//! - #7 Diagnostics & Health Check Modal (GPU, VRAM, RAM, Power, OCR Cache, Logs, Export)
//! - #18 Verified SHA-256 Auto-Updater Banner
//! - #24 Minimalist Reading Ruler / Focus Band Overlay
//! - #28 Slim Overlay Scrollbar with Live Page-Thumbnail Scrubber
//! - #29 Tool-Switch Micro-Toast (0.8s translucent glass badge)
//! - #30 Minimalist Spotlight Command Palette (`Ctrl+K`)

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use egui::{
    Align2, Area, Color32, CornerRadius, FontFamily, FontId, Id, Key, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, TextureHandle, Vec2,
};

use crate::features::UpdateStatus;
use crate::models::{
    Annotation, AnnotationKind, AppPrefs, BookmarkEntry, MicaBackdrop, PalettePreset, ThemeMode,
    Tool,
};
use crate::win11_style::{fluent_acrylic_frame, icon_text, icons, FluentPalette};
use crate::win_stability::{format_diagnostics_report, PowerStatus};

// =========================================================================
// 1. STUDY / POMODORO TIMER
// =========================================================================

pub struct StudyTimer {
    pub running: bool,
    pub duration_secs: u32,
    pub remaining_secs: f32,
    pub last_tick: Option<Instant>,
}

impl Default for StudyTimer {
    fn default() -> Self {
        Self {
            running: false,
            duration_secs: 25 * 60,
            remaining_secs: (25 * 60) as f32,
            last_tick: None,
        }
    }
}

impl StudyTimer {
    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        if !self.running {
            self.last_tick = None;
            return false;
        }
        let now = Instant::now();
        if let Some(prev) = self.last_tick {
            let dt = now.duration_since(prev).as_secs_f32().min(2.0);
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        }
        self.last_tick = Some(now);
        if self.remaining_secs <= 0.01 {
            self.running = false;
            self.last_tick = None;
            return true;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        false
    }

    pub fn formatted(&self) -> String {
        let total = self.remaining_secs.ceil() as u32;
        format!("{:02}:{:02}", total / 60, total % 60)
    }

    pub fn toggle(&mut self) {
        if self.remaining_secs <= 0.5 {
            self.remaining_secs = self.duration_secs as f32;
        }
        self.running = !self.running;
        self.last_tick = if self.running { Some(Instant::now()) } else { None };
    }

    pub fn cycle_preset(&mut self) {
        self.duration_secs = match self.duration_secs {
            1500 => 3000,
            3000 => 900,
            _ => 1500,
        };
        self.remaining_secs = self.duration_secs as f32;
        self.running = false;
        self.last_tick = None;
    }
}

pub fn draw_shortcuts_editor_window(
    ctx: &egui::Context,
    open: &mut bool,
    prefs: &mut AppPrefs,
    p: &FluentPalette,
) -> bool {
    if !*open {
        return false;
    }
    let mut changed = false;
    let mut win_open = true;

    egui::Window::new("Customize Floating Bar & 1–9 Shortcuts")
        .open(&mut win_open)
        .resizable(false)
        .default_width(360.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Assign your favorite tools to keys 1–9 on the floating quick bar.")
                    .size(12.0)
                    .color(p.text_secondary),
            );
            ui.add_space(8.0);

            for idx in 0..9 {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Key {}:", idx + 1))
                            .strong()
                            .size(12.5)
                            .color(p.text_primary),
                    );
                    let cur = prefs.shortcut_slots[idx];
                    egui::ComboBox::from_id_salt(("slot_combo", idx))
                        .width(210.0)
                        .selected_text(cur.label())
                        .show_ui(ui, |ui| {
                            for tool in Tool::ALL {
                                if ui
                                    .selectable_value(&mut prefs.shortcut_slots[idx], tool, tool.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                });
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Reset to Defaults").size(12.0).color(p.text_primary))
                            .fill(p.card_bg)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    prefs.shortcut_slots = Tool::DEFAULT_SLOTS;
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Done").size(12.0).color(p.accent_text))
                                .fill(p.accent)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(72.0, 28.0)),
                        )
                        .clicked()
                    {
                        *open = false;
                    }
                });
            });
        });

    if !win_open {
        *open = false;
    }
    changed
}

pub fn format_notes_markdown(doc_title: &str, pdf_path: &Path, annotations: &[Annotation]) -> String {
    let mut active: Vec<&Annotation> = annotations
        .iter()
        .filter(|a| !a.is_deleted && !matches!(a.kind, AnnotationKind::SavedNative { .. }))
        .collect();
    active.sort_by_key(|a| (a.page_index, a.id));

    let mut md = String::new();
    md.push_str(&format!("# Study Notes — {doc_title}\n\n"));
    md.push_str(&format!("> Source: `{}`  \n", pdf_path.display()));
    md.push_str(&format!("> Total annotations: {}\n\n---\n\n", active.len()));

    let mut last_page: Option<usize> = None;
    for a in active {
        if last_page != Some(a.page_index) {
            md.push_str(&format!("## Page {}\n\n", a.page_index + 1));
            last_page = Some(a.page_index);
        }
        let col_tag = a
            .color()
            .map(|c| format!(" ({})", c.color_name()))
            .unwrap_or_default();
        let kind = a.kind_label();
        let body = a.summary_text().replace('\n', "\n  ");
        md.push_str(&format!("- **{kind}{col_tag}:** {body}\n"));
    }
    md
}

pub fn draw_study_timer_inline(ui: &mut egui::Ui, timer: &mut StudyTimer, p: &FluentPalette) {
    let col = if timer.running { p.accent } else { p.text_secondary };
    let resp = ui
        .add(
            egui::Button::new(
                RichText::new(format!("{} {}", icons::TIMER, timer.formatted()))
                    .size(11.5)
                    .color(if timer.running { p.accent } else { p.text_primary }),
            )
            .fill(if timer.running {
                p.accent.gamma_multiply(0.14)
            } else {
                Color32::TRANSPARENT
            })
            .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(7)),
        )
        .on_hover_text("Study Timer: click to Start/Pause · right-click to switch 25m / 50m / 15m");
    if resp.clicked() {
        timer.toggle();
    }
    if resp.secondary_clicked() {
        timer.cycle_preset();
    }
}

// =========================================================================
// 2. DIAGNOSTICS & HEALTH CHECK MODAL (#7)
// =========================================================================

pub enum DiagnosticsAction {
    ClearOcrCache,
    OpenLogsFolder,
    CheckUpdatesNow,
    CopyReport(String),
    ExportReport(String),
}

#[allow(clippy::too_many_arguments)]
pub fn draw_diagnostics_window(
    ctx: &egui::Context,
    open: &mut bool,
    gpu_info: &str,
    vram_used: usize,
    vram_budget: usize,
    hw_summary: &str,
    power: PowerStatus,
    ocr_files: usize,
    ocr_bytes: u64,
    ocr_langs: &[String],
    pen_seen: bool,
    open_tabs: usize,
    p: &FluentPalette,
) -> Option<DiagnosticsAction> {
    if !*open {
        return None;
    }
    let mut act = None;
    let mut win_open = true;

    let report = format_diagnostics_report(
        gpu_info,
        vram_used,
        vram_budget,
        hw_summary,
        power,
        ocr_files,
        ocr_bytes,
        ocr_langs,
        pen_seen,
        open_tabs,
    );

    egui::Window::new("Rust Pdf v3.0 — System Diagnostics & Health Check")
        .open(&mut win_open)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            let vram_frac = (vram_used as f32 / vram_budget.max(1) as f32).clamp(0.0, 1.0);
            egui::Grid::new("diag_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("GPU Engine:").strong().color(p.text_secondary));
                    ui.label(RichText::new(gpu_info).color(p.text_primary));
                    ui.end_row();

                    ui.label(RichText::new("VRAM Budget:").strong().color(p.text_secondary));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{:.1} MB / {:.0} MB ({:.0}%)",
                                vram_used as f64 / (1024.0 * 1024.0),
                                vram_budget as f64 / (1024.0 * 1024.0),
                                vram_frac * 100.0
                            ))
                            .color(p.text_primary),
                        );
                        ui.add(egui::ProgressBar::new(vram_frac).desired_width(240.0));
                    });
                    ui.end_row();

                    ui.label(RichText::new("Memory Profile:").strong().color(p.text_secondary));
                    ui.label(RichText::new(hw_summary).color(p.text_primary));
                    ui.end_row();

                    ui.label(RichText::new("Power Mode:").strong().color(p.text_secondary));
                    ui.label(RichText::new(power.summary()).color(p.text_primary));
                    ui.end_row();

                    ui.label(RichText::new("OCR Packs:").strong().color(p.text_secondary));
                    ui.label(
                        RichText::new(if ocr_langs.is_empty() {
                            "No Windows OCR packs found".into()
                        } else {
                            ocr_langs.join(", ")
                        })
                        .color(p.text_primary),
                    );
                    ui.end_row();

                    ui.label(RichText::new("OCR Disk Cache:").strong().color(p.text_secondary));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{ocr_files} pages ({:.2} MB / 50 MB)",
                                ocr_bytes as f64 / (1024.0 * 1024.0)
                            ))
                            .color(p.text_primary),
                        );
                        if ui.small_button("Clear Cache").clicked() {
                            act = Some(DiagnosticsAction::ClearOcrCache);
                        }
                    });
                    ui.end_row();

                    ui.label(RichText::new("XP-Pen Stylus:").strong().color(p.text_secondary));
                    ui.label(
                        RichText::new(if pen_seen {
                            "Detected (WM_POINTER active)"
                        } else {
                            "Ready (touch pen to screen to activate)"
                        })
                        .color(p.text_primary),
                    );
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Recent Diagnostics Log").strong().size(12.0));
            egui::ScrollArea::vertical()
                .max_height(150.0)
                .show(ui, |ui| {
                    let mut preview = report.clone();
                    ui.add(
                        egui::TextEdit::multiline(&mut preview)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Copy Report").clicked() {
                    act = Some(DiagnosticsAction::CopyReport(report.clone()));
                }
                if ui.button("Export .txt...").clicked() {
                    act = Some(DiagnosticsAction::ExportReport(report.clone()));
                }
                if ui.button("Open Logs Folder").clicked() {
                    act = Some(DiagnosticsAction::OpenLogsFolder);
                }
                if ui.button("Check for Updates").clicked() {
                    act = Some(DiagnosticsAction::CheckUpdatesNow);
                }
            });
        });

    if !win_open {
        *open = false;
    }
    act
}

// =========================================================================
// 3. VERIFIED SHA-256 AUTO-UPDATER BANNER (#18)
// =========================================================================

pub enum UpdateBannerAction {
    Download {
        version: String,
        installer_url: String,
        sha256_url: Option<String>,
    },
    Install(std::path::PathBuf),
    Dismiss,
}

pub fn draw_update_banner(
    ctx: &egui::Context,
    status: &UpdateStatus,
    p: &FluentPalette,
) -> Option<UpdateBannerAction> {
    let mut act = None;
    match status {
        UpdateStatus::Available {
            version,
            installer_url,
            sha256_url,
            ..
        } => {
            Area::new(Id::new("win11_update_banner"))
                .anchor(Align2::RIGHT_TOP, Vec2::new(-18.0, 92.0))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(p, 12, 12, 8).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(icon_text(icons::UPDATE, 14.0, p.accent));
                            ui.label(
                                RichText::new(format!("Rust Pdf {version} available"))
                                    .strong()
                                    .size(12.5)
                                    .color(p.text_primary),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Download & Verify").size(11.5).color(p.accent_text),
                                    )
                                    .fill(p.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                act = Some(UpdateBannerAction::Download {
                                    version: version.clone(),
                                    installer_url: installer_url.clone(),
                                    sha256_url: sha256_url.clone(),
                                });
                            }
                            if ui
                                .add(egui::Button::new(icon_text(icons::CANCEL, 10.5, p.text_secondary)).frame(false))
                                .clicked()
                            {
                                act = Some(UpdateBannerAction::Dismiss);
                            }
                        });
                    });
                });
        }
        UpdateStatus::Downloading { version } => {
            Area::new(Id::new("win11_update_banner"))
                .anchor(Align2::RIGHT_TOP, Vec2::new(-18.0, 92.0))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(p, 12, 12, 8).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(format!("Downloading & verifying SHA-256 for {version}..."))
                                    .size(12.0)
                                    .color(p.text_primary),
                            );
                        });
                    });
                });
        }
        UpdateStatus::ReadyToInstall {
            version,
            installer_path,
            sha256_verified,
        } => {
            Area::new(Id::new("win11_update_banner"))
                .anchor(Align2::RIGHT_TOP, Vec2::new(-18.0, 92.0))
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(p, 12, 12, 8).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(icon_text(icons::CHECK, 14.0, p.indexed_green));
                            let badge = if *sha256_verified {
                                format!("{version} verified (SHA-256)")
                            } else {
                                format!("{version} ready")
                            };
                            ui.label(RichText::new(badge).strong().size(12.0).color(p.text_primary));
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Install Now").size(11.5).color(p.accent_text),
                                    )
                                    .fill(p.indexed_green)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                act = Some(UpdateBannerAction::Install(installer_path.clone()));
                            }
                            if ui
                                .add(egui::Button::new(icon_text(icons::CANCEL, 10.5, p.text_secondary)).frame(false))
                                .clicked()
                            {
                                act = Some(UpdateBannerAction::Dismiss);
                            }
                        });
                    });
                });
        }
        _ => {}
    }
    act
}

// =========================================================================
// 4. MINIMALIST READING RULER / FOCUS BAND (#24)
// =========================================================================

pub fn draw_reading_ruler_overlay(
    ctx: &egui::Context,
    viewport_rect: Rect,
    ruler_y: &mut f32,
    band_height: f32,
    dim_opacity: f32,
    p: &FluentPalette,
) {
    if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
        if viewport_rect.contains(pos) {
            *ruler_y = pos.y;
        }
    }
    if !ctx.wants_keyboard_input() {
        let up = ctx.input(|i| i.key_pressed(Key::ArrowUp));
        let down = ctx.input(|i| i.key_pressed(Key::ArrowDown));
        if up {
            *ruler_y = (*ruler_y - 22.0).max(viewport_rect.top() + 20.0);
        } else if down {
            *ruler_y = (*ruler_y + 22.0).min(viewport_rect.bottom() - 20.0);
        }
    }

    let cy = ruler_y.clamp(viewport_rect.top() + band_height * 0.5, viewport_rect.bottom() - band_height * 0.5);
    let half = (band_height * 0.5).clamp(12.0, 90.0);
    let top_y = (cy - half).max(viewport_rect.top());
    let bot_y = (cy + half).min(viewport_rect.bottom());

    let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::new("win11_reading_ruler")));
    let alpha = (dim_opacity.clamp(0.10, 0.72) * 255.0).round() as u8;
    let veil = Color32::from_black_alpha(alpha);

    if top_y > viewport_rect.top() {
        painter.rect_filled(
            Rect::from_min_max(viewport_rect.left_top(), Pos2::new(viewport_rect.right(), top_y)),
            CornerRadius::ZERO,
            veil,
        );
    }
    if bot_y < viewport_rect.bottom() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(viewport_rect.left(), bot_y), viewport_rect.right_bottom()),
            CornerRadius::ZERO,
            veil,
        );
    }
    // Hairline accent guide edges along the calm focus window
    let guide_col = p.accent.gamma_multiply(0.55);
    painter.line_segment(
        [Pos2::new(viewport_rect.left(), top_y), Pos2::new(viewport_rect.right(), top_y)],
        Stroke::new(1.0_f32, guide_col),
    );
    painter.line_segment(
        [Pos2::new(viewport_rect.left(), bot_y), Pos2::new(viewport_rect.right(), bot_y)],
        Stroke::new(1.0_f32, guide_col),
    );
}

// =========================================================================
// 5. OVERLAY SCROLLBAR WITH LIVE PAGE-THUMBNAIL SCRUBBER (#28)
// =========================================================================

pub struct ScrubberOutcome {
    pub jump_to_page: Option<usize>,
    pub request_thumb: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_thumbnail_scrubber_scrollbar(
    ctx: &egui::Context,
    viewport_rect: Rect,
    current_page: usize,
    total_pages: usize,
    bookmarks: &[BookmarkEntry],
    thumb_textures: &HashMap<usize, TextureHandle>,
    p: &FluentPalette,
) -> ScrubberOutcome {
    let mut out = ScrubberOutcome {
        jump_to_page: None,
        request_thumb: None,
    };
    if total_pages <= 1 || viewport_rect.height() < 120.0 {
        return out;
    }

    let rail_w = 14.0_f32;
    let rail_rect = Rect::from_min_max(
        Pos2::new(viewport_rect.right() - rail_w - 4.0, viewport_rect.top() + 14.0),
        Pos2::new(viewport_rect.right() - 4.0, viewport_rect.bottom() - 64.0),
    );
    if rail_rect.height() < 60.0 {
        return out;
    }

    let area_resp = Area::new(Id::new("win11_thumb_scrubber_rail"))
        .fixed_pos(rail_rect.min)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            ui.allocate_rect(rail_rect, Sense::click_and_drag())
        });
    let resp = area_resp.inner;
    let active = resp.hovered() || resp.dragged();

    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::new("win11_thumb_scrubber_paint"),
    ));

    // Subtle slim track (auto-hides to ultra-thin line when not hovered!)
    let track_w = if active { 6.0 } else { 3.0 };
    let track_rect = Rect::from_min_max(
        Pos2::new(rail_rect.right() - track_w - 2.0, rail_rect.top()),
        Pos2::new(rail_rect.right() - 2.0, rail_rect.bottom()),
    );
    painter.rect_filled(
        track_rect,
        CornerRadius::same(3),
        p.border_strong.gamma_multiply(if active { 0.45 } else { 0.22 }),
    );

    let frac = (current_page as f32 / (total_pages - 1).max(1) as f32).clamp(0.0, 1.0);
    let thumb_h = (rail_rect.height() / (total_pages as f32 * 0.15).max(3.5)).clamp(24.0, 72.0);
    let thumb_y = rail_rect.top() + frac * (rail_rect.height() - thumb_h);
    let thumb_rect = Rect::from_min_size(
        Pos2::new(track_rect.left() - if active { 1.0 } else { 0.0 }, thumb_y),
        Vec2::new(track_w + if active { 2.0 } else { 0.0 }, thumb_h),
    );
    painter.rect_filled(
        thumb_rect,
        CornerRadius::same(4),
        if active {
            p.accent
        } else {
            p.text_secondary.gamma_multiply(0.55)
        },
    );

    if active {
        if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
            let t = ((pos.y - rail_rect.top()) / rail_rect.height()).clamp(0.0, 1.0);
            let target_pg = ((t * (total_pages - 1) as f32).round() as usize).min(total_pages - 1);

            if !thumb_textures.contains_key(&target_pg) {
                out.request_thumb = Some(target_pg);
            }
            if resp.clicked() || resp.dragged() {
                out.jump_to_page = Some(target_pg);
            }

            // Find closest chapter heading <= target_pg
            let chapter = bookmarks
                .iter()
                .filter(|b| b.page_index <= target_pg)
                .max_by_key(|b| b.page_index)
                .map(|b| b.title.as_str())
                .unwrap_or("");

            // Crisp floating thumbnail preview card right next to the scrollbar!
            let card_w = 136.0_f32;
            let card_h = 186.0_f32;
            let card_x = (rail_rect.left() - card_w - 14.0).max(16.0);
            let card_y = (pos.y - card_h * 0.5).clamp(viewport_rect.top() + 10.0, viewport_rect.bottom() - card_h - 14.0);

            Area::new(Id::new("win11_scrubber_preview_card"))
                .fixed_pos(Pos2::new(card_x, card_y))
                .order(Order::Tooltip)
                .interactable(false)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(p, 10, 8, 8).show(ui, |ui| {
                        ui.set_width(card_w - 16.0);
                        ui.vertical_centered(|ui| {
                            let (pr, _) = ui.allocate_exact_size(Vec2::new(112.0, 140.0), Sense::hover());
                            ui.painter().rect_filled(pr, CornerRadius::same(5), p.card_preview_bg);
                            if let Some(tex) = thumb_textures.get(&target_pg) {
                                ui.painter().image(
                                    tex.id(),
                                    pr.shrink(2.0),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else {
                                ui.painter().text(
                                    pr.center(),
                                    Align2::CENTER_CENTER,
                                    format!("{}", target_pg + 1),
                                    FontId::proportional(20.0),
                                    p.text_secondary,
                                );
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("Page {} / {total_pages}", target_pg + 1))
                                    .strong()
                                    .size(11.5)
                                    .color(p.text_primary),
                            );
                            if !chapter.is_empty() {
                                let short: String = chapter.chars().take(20).collect();
                                ui.label(
                                    RichText::new(short)
                                        .size(10.5)
                                        .color(p.text_secondary),
                                );
                            }
                        });
                    });
                });
        }
    }

    out
}

// =========================================================================
// 6. TOOL-SWITCH MICRO-TOAST (0.8s FLOATING GLASS PILL) (#29)
// =========================================================================

pub struct ToolSwitchToast {
    pub label: String,
    pub accent_dot: Color32,
    pub shown_at: Option<Instant>,
}

impl Default for ToolSwitchToast {
    fn default() -> Self {
        Self {
            label: String::new(),
            accent_dot: Color32::TRANSPARENT,
            shown_at: None,
        }
    }
}

impl ToolSwitchToast {
    pub fn show(&mut self, label: impl Into<String>, accent_dot: Color32) {
        self.label = label.into();
        self.accent_dot = accent_dot;
        self.shown_at = Some(Instant::now());
    }

    pub fn draw(&mut self, ctx: &egui::Context, p: &FluentPalette) {
        let Some(t0) = self.shown_at else {
            return;
        };
        let elapsed = t0.elapsed().as_secs_f32();
        if elapsed >= 0.95 {
            self.shown_at = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(32));
        let alpha = if elapsed > 0.65 {
            ((0.95 - elapsed) / 0.30).clamp(0.0, 1.0)
        } else {
            1.0
        };

        Area::new(Id::new("win11_tool_micro_toast"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -76.0))
            .order(Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                let bg = p.acrylic_bg.gamma_multiply(alpha);
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle.gamma_multiply(alpha)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (dr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(
                                dr.center(),
                                4.5,
                                self.accent_dot.gamma_multiply(alpha),
                            );
                            ui.label(
                                RichText::new(&self.label)
                                    .strong()
                                    .size(12.5)
                                    .color(p.text_primary.gamma_multiply(alpha)),
                            );
                        });
                    });
            });
    }
}

// =========================================================================
// 7. MINIMALIST SPOTLIGHT COMMAND PALETTE (`Ctrl+K`) (#30)
// =========================================================================

#[derive(Default)]
pub struct CommandPaletteState {
    pub open: bool,
    pub query: String,
    pub selected_idx: usize,
    pub focus_input: bool,
}

#[derive(Clone)]
pub enum PaletteAction {
    JumpToPage(usize),
    ToggleZenMode,
    ToggleReadingRuler,
    ToggleTwoPageSpread,
    ToggleSplitScreen,
    ToggleTrimMargins,
    ToggleHideAnnotations,
    ToggleStudyTimer,
    ToggleAmbientTint,
    SetThemeMode(ThemeMode),
    SetPalettePreset(PalettePreset),
    SetMicaBackdrop(MicaBackdrop),
    SelectTool(Tool),
    OpenSignaturePad,
    ApplyPendingRedactions,
    StripMetadata,
    ExportAnnotatedPages,
    FlattenAnnotations,
    ExportNotesMarkdown,
    RunOcrPage,
    PrintDocument,
    OpenDiagnostics,
    OpenShortcutsEditor,
    CheckUpdates,
    OpenFileDialog,
    GoHome,
}

struct PaletteEntry {
    icon: &'static str,
    title: String,
    subtitle: String,
    shortcut: &'static str,
    action: PaletteAction,
}

/// Renders the centered Windows 11 Spotlight-style glass Command Palette (`Ctrl+K`) (#30).
#[allow(clippy::too_many_arguments)]
pub fn draw_command_palette(
    ctx: &egui::Context,
    state: &mut CommandPaletteState,
    has_doc: bool,
    page_count: usize,
    bookmarks: &[BookmarkEntry],
    zen_mode: bool,
    prefs: &AppPrefs,
    p: &FluentPalette,
) -> Option<PaletteAction> {
    if !state.open {
        return None;
    }

    let mut chosen: Option<PaletteAction> = None;
    let q = state.query.trim();
    let q_low = q.to_lowercase();

    let mut entries: Vec<PaletteEntry> = Vec::new();

    // Direct `:142` or `142` page jump right at the top!
    if has_doc && page_count > 0 {
        let num_str = q.trim_start_matches(':').trim_start_matches('p').trim();
        if let Ok(pg_num) = num_str.parse::<usize>() {
            if pg_num >= 1 && pg_num <= page_count {
                entries.push(PaletteEntry {
                    icon: icons::PAGE,
                    title: format!("Jump to Page {pg_num}"),
                    subtitle: format!("of {page_count} pages"),
                    shortcut: "Enter",
                    action: PaletteAction::JumpToPage(pg_num - 1),
                });
            }
        }
    }

    // Core commands & toggles
    let mut base: Vec<PaletteEntry> = vec![
        PaletteEntry {
            icon: icons::FULLSCREEN,
            title: if zen_mode { "Exit Zen Reading Mode".into() } else { "Enter Zen Distraction-Free Mode".into() },
            subtitle: "Hide all bars for pure reading focus".into(),
            shortcut: "F10",
            action: PaletteAction::ToggleZenMode,
        },
        PaletteEntry {
            icon: icons::RULER,
            title: if prefs.reading_ruler { "Turn Off Reading Ruler".into() } else { "Turn On Reading Ruler / Focus Band".into() },
            subtitle: "Soft focus band following cursor & arrows".into(),
            shortcut: "",
            action: PaletteAction::ToggleReadingRuler,
        },
        PaletteEntry {
            icon: icons::EYE_OFF,
            title: if prefs.hide_all_annotations { "Show All Annotations".into() } else { "Hide All Annotations (Active Recall)".into() },
            subtitle: "Toggle visibility of highlights, ink & notes".into(),
            shortcut: "Ctrl+Shift+H",
            action: PaletteAction::ToggleHideAnnotations,
        },
        PaletteEntry {
            icon: icons::TWO_PAGE,
            title: "Toggle Two-Page Book Spread".into(),
            subtitle: "Side-by-side pages with realistic book-spine gutter".into(),
            shortcut: "",
            action: PaletteAction::ToggleTwoPageSpread,
        },
        PaletteEntry {
            icon: icons::SPLIT_VIEW,
            title: "Toggle Split-Screen Compare".into(),
            subtitle: "Compare two open PDF tabs side-by-side".into(),
            shortcut: "",
            action: PaletteAction::ToggleSplitScreen,
        },
        PaletteEntry {
            icon: icons::CROP,
            title: "Toggle Smart Margin Auto-Crop".into(),
            subtitle: "Trim blank white borders automatically".into(),
            shortcut: "",
            action: PaletteAction::ToggleTrimMargins,
        },
        PaletteEntry {
            icon: icons::SIGNATURE,
            title: "Handwritten & Image Signatures...".into(),
            subtitle: "Draw XP-Pen signature or stamp saved signature".into(),
            shortcut: "",
            action: PaletteAction::OpenSignaturePad,
        },
        PaletteEntry {
            icon: icons::REDACT,
            title: "Tool: True Permanent Redaction".into(),
            subtitle: "Mark sensitive text/areas to permanently strip".into(),
            shortcut: "",
            action: PaletteAction::SelectTool(Tool::Redact),
        },
        PaletteEntry {
            icon: icons::SHIELD,
            title: "Apply Pending Redactions Permanently".into(),
            subtitle: "Strip underlying PDF text & objects under redaction boxes".into(),
            shortcut: "",
            action: PaletteAction::ApplyPendingRedactions,
        },
        PaletteEntry {
            icon: icons::CALLOUT,
            title: "Tool: Callout Text Box (with Leader Arrow)".into(),
            subtitle: "Point to diagrams or equations with a linked note box".into(),
            shortcut: "",
            action: PaletteAction::SelectTool(Tool::Callout),
        },
        PaletteEntry {
            icon: icons::EXPORT,
            title: "Export Annotated & Bookmarked Pages Only...".into(),
            subtitle: "Create a condensed study-guide PDF".into(),
            shortcut: "",
            action: PaletteAction::ExportAnnotatedPages,
        },
        PaletteEntry {
            icon: icons::SAVE_AS,
            title: "Flatten Annotations into PDF Copy...".into(),
            subtitle: "Bake all ink, highlights & forms for universal viewers".into(),
            shortcut: "",
            action: PaletteAction::FlattenAnnotations,
        },
        PaletteEntry {
            icon: icons::SHIELD,
            title: "Strip All PDF Metadata (Privacy Scrub)...".into(),
            subtitle: "Remove hidden author, creator & timestamp info".into(),
            shortcut: "",
            action: PaletteAction::StripMetadata,
        },
        PaletteEntry {
            icon: icons::NOTE,
            title: "Export Study Notes to Markdown...".into(),
            subtitle: "Save all highlights, underlines & notes as .md".into(),
            shortcut: "",
            action: PaletteAction::ExportNotesMarkdown,
        },
        PaletteEntry {
            icon: icons::OCR,
            title: "Run Enhanced Windows 11 OCR on Current Page".into(),
            subtitle: "Recognize text on scanned books or dark slides".into(),
            shortcut: "",
            action: PaletteAction::RunOcrPage,
        },
        PaletteEntry {
            icon: icons::PRINT,
            title: "Print PDF (Native Windows Print)...".into(),
            subtitle: "300-DPI background printing with Cancel support".into(),
            shortcut: "Ctrl+P",
            action: PaletteAction::PrintDocument,
        },
        PaletteEntry {
            icon: icons::TIMER,
            title: "Toggle Study / Pomodoro Timer".into(),
            subtitle: "25m / 50m / 15m focus sessions".into(),
            shortcut: "",
            action: PaletteAction::ToggleStudyTimer,
        },
        PaletteEntry {
            icon: icons::MOON,
            title: "Theme: Dark Mode (GPU Shader)".into(),
            subtitle: "Zero-CPU hue-preserving dark reading".into(),
            shortcut: "",
            action: PaletteAction::SetThemeMode(ThemeMode::Dark),
        },
        PaletteEntry {
            icon: icons::SUN,
            title: "Theme: Light Mode".into(),
            subtitle: "Crisp Windows 11 Fluent Light".into(),
            shortcut: "",
            action: PaletteAction::SetThemeMode(ThemeMode::Light),
        },
        PaletteEntry {
            icon: icons::LIBRARY,
            title: "Theme: Warm Sepia (Eye-Care GPU Shader)".into(),
            subtitle: "Warm parchment paper comfort".into(),
            shortcut: "",
            action: PaletteAction::SetThemeMode(ThemeMode::Sepia),
        },
        PaletteEntry {
            icon: icons::SETTINGS,
            title: "Theme: Auto (Sync Windows 11)".into(),
            subtitle: "Follow OS Light/Dark mode automatically".into(),
            shortcut: "",
            action: PaletteAction::SetThemeMode(ThemeMode::Auto),
        },
    ];

    for preset in PalettePreset::ALL {
        base.push(PaletteEntry {
            icon: icons::BOLT,
            title: format!("Palette Preset: {}", preset.label()),
            subtitle: "Curated Fluent accent & surface palette".into(),
            shortcut: "",
            action: PaletteAction::SetPalettePreset(preset),
        });
    }
    for mat in MicaBackdrop::ALL {
        base.push(PaletteEntry {
            icon: icons::SETTINGS,
            title: format!("Window Material: {}", mat.label()),
            subtitle: "Native Windows 11 DWM backdrop".into(),
            shortcut: "",
            action: PaletteAction::SetMicaBackdrop(mat),
        });
    }
    base.extend([
        PaletteEntry {
            icon: icons::BOLT,
            title: "Toggle Subtle Book-Cover Ambient Backdrop Tint".into(),
            subtitle: "Softly tint canvas from page 1 cover hue".into(),
            shortcut: "",
            action: PaletteAction::ToggleAmbientTint,
        },
        PaletteEntry {
            icon: icons::DIAGNOSTICS,
            title: "System Diagnostics, VRAM & Health Check...".into(),
            subtitle: "Inspect DirectX/wgpu backend, VRAM, OCR cache & logs".into(),
            shortcut: "",
            action: PaletteAction::OpenDiagnostics,
        },
        PaletteEntry {
            icon: icons::EDIT,
            title: "Customize 1–9 Floating Bar Shortcuts...".into(),
            subtitle: "Rebind quick tools on the floating bar".into(),
            shortcut: "",
            action: PaletteAction::OpenShortcutsEditor,
        },
        PaletteEntry {
            icon: icons::UPDATE,
            title: "Check for Rust Pdf Updates (GitHub SHA-256)...".into(),
            subtitle: "Verify and download the latest release".into(),
            shortcut: "",
            action: PaletteAction::CheckUpdates,
        },
        PaletteEntry {
            icon: icons::OPEN,
            title: "Open PDF File...".into(),
            subtitle: "Browse for a PDF on disk".into(),
            shortcut: "Ctrl+O",
            action: PaletteAction::OpenFileDialog,
        },
        PaletteEntry {
            icon: icons::HOME,
            title: "Go to Home Library & Virtual Folders".into(),
            subtitle: "View recent books, folders & Continue Reading".into(),
            shortcut: "",
            action: PaletteAction::GoHome,
        },
    ]);

    // Include TOC chapters / bookmarks when a PDF is open!
    if has_doc {
        for bm in bookmarks.iter().take(120) {
            base.push(PaletteEntry {
                icon: icons::BOOKMARK,
                title: format!("Chapter: {}", bm.title),
                subtitle: format!("Page {}", bm.page_index + 1),
                shortcut: "",
                action: PaletteAction::JumpToPage(bm.page_index),
            });
        }
    }

    for item in base {
        if q_low.is_empty()
            || item.title.to_lowercase().contains(&q_low)
            || item.subtitle.to_lowercase().contains(&q_low)
        {
            entries.push(item);
        }
    }
    if entries.len() > 20 {
        entries.truncate(20);
    }
    if state.selected_idx >= entries.len() {
        state.selected_idx = 0;
    }

    // Keyboard navigation inside Spotlight modal
    let (up, down, enter, esc) = ctx.input(|i| {
        (
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
        )
    });
    if esc {
        state.open = false;
        return None;
    }
    if up && !entries.is_empty() {
        state.selected_idx = if state.selected_idx == 0 {
            entries.len() - 1
        } else {
            state.selected_idx - 1
        };
    }
    if down && !entries.is_empty() {
        state.selected_idx = (state.selected_idx + 1) % entries.len();
    }
    if enter {
        if let Some(e) = entries.get(state.selected_idx) {
            chosen = Some(e.action.clone());
            state.open = false;
            return chosen;
        }
    }

    // Subtle backdrop scrim
    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("cmd_pal_scrim")))
        .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(72));

    let area = Area::new(Id::new("win11_command_palette"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 86.0))
        .order(Order::Tooltip)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, 14, 12, 10).show(ui, |ui| {
                ui.set_width(520.0_f32.min(screen.width() - 32.0));
                ui.horizontal(|ui| {
                    ui.label(icon_text(icons::COMMAND, 16.0, p.accent));
                    let resp = ui.add_sized(
                        [ui.available_width() - 28.0, 32.0],
                        egui::TextEdit::singleline(&mut state.query)
                            .frame(false)
                            .font(FontId::proportional(15.0))
                            .hint_text("Type a command, theme, chapter, or :page number..."),
                    );
                    if state.focus_input {
                        resp.request_focus();
                        state.focus_input = false;
                    }
                    if resp.changed() {
                        state.selected_idx = 0;
                    }
                    if ui
                        .add(egui::Button::new(icon_text(icons::CANCEL, 12.0, p.text_secondary)).frame(false))
                        .clicked()
                    {
                        state.open = false;
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        if entries.is_empty() {
                            ui.add_space(16.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("No matching commands or chapters")
                                        .size(12.5)
                                        .color(p.text_secondary),
                                );
                            });
                            ui.add_space(16.0);
                        }
                        for (idx, item) in entries.iter().enumerate() {
                            let selected = idx == state.selected_idx;
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 40.0),
                                Sense::click(),
                            );
                            if selected {
                                ui.painter().rect_filled(r, CornerRadius::same(8), p.control_active);
                                let bar = Rect::from_min_size(
                                    Pos2::new(r.left() + 3.0, r.center().y - 9.0),
                                    Vec2::new(3.0, 18.0),
                                );
                                ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, CornerRadius::same(8), p.control_hover);
                            }

                            ui.painter().text(
                                Pos2::new(r.left() + 20.0, r.center().y),
                                Align2::CENTER_CENTER,
                                item.icon,
                                FontId::new(14.5, FontFamily::Name("FluentIcons".into())),
                                if selected { p.accent } else { p.text_secondary },
                            );
                            ui.painter().text(
                                Pos2::new(r.left() + 38.0, r.top() + 13.0),
                                Align2::LEFT_CENTER,
                                &item.title,
                                FontId::proportional(13.0),
                                p.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(r.left() + 38.0, r.bottom() - 11.0),
                                Align2::LEFT_CENTER,
                                &item.subtitle,
                                FontId::proportional(11.0),
                                p.text_secondary,
                            );
                            if !item.shortcut.is_empty() {
                                ui.painter().text(
                                    Pos2::new(r.right() - 12.0, r.center().y),
                                    Align2::RIGHT_CENTER,
                                    item.shortcut,
                                    FontId::proportional(11.0),
                                    p.text_secondary,
                                );
                            }
                            if resp.clicked() {
                                chosen = Some(item.action.clone());
                                state.open = false;
                            }
                        }
                    });
            });
        });

    if ctx.input(|i| i.pointer.primary_pressed()) {
        if let Some(pp) = ctx.input(|i| i.pointer.interact_pos()) {
            if !area.response.rect.contains(pp) {
                state.open = false;
            }
        }
    }

    chosen
}
