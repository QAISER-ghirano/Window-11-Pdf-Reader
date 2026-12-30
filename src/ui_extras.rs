//! Compact UI helpers for Rust PDF Reader v2.0.0:
//! - Study / Pomodoro Focus Timer (#12)
//! - Customizable 1–9 Floating Bar Shortcuts Modal (#18)
//! - Structured Study Notes Markdown Exporter (#1)

use std::path::Path;
use std::time::Instant;

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::models::{Annotation, AnnotationKind, AppPrefs, Tool};
use crate::win11_style::{icons, FluentPalette};

/// Compact study / Pomodoro timer chip (#12).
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
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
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
            1500 => 3000, // 25m -> 50m
            3000 => 900,  // 50m -> 15m
            _ => 1500,    // -> 25m
        };
        self.remaining_secs = self.duration_secs as f32;
        self.running = false;
        self.last_tick = None;
    }
}

/// Modal window letting the user assign any tool to Floating Bar keys `1`–`9` (#18).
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
                                if ui.selectable_value(&mut prefs.shortcut_slots[idx], tool, tool.label()).changed() {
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

/// Generates clean, study-ready Markdown from all Highlights, Underlines, Text Boxes & Sticky Notes (#1).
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

/// Draws a tiny compact Study Timer chip inside the bottom-left floating bar when enabled (#12).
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
