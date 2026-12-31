use std::collections::HashMap;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, Vec2,
};

use crate::models::{
    format_bytes, Annotation, AnnotationKind, BookmarkEntry, DigitalSignatureSummary,
    PageNoteTemplate, Rgba,
};
use crate::pdf_engine::{PageOrganizerOp, PdfSecurityInfo};
use crate::win11_style::{icon_text, icons, toolbar_icon_btn, FluentPalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Contents,
    Pages,
    Notes,
    Security,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotesKindFilter {
    #[default]
    All,
    Highlights,
    Underlines,
    TextAndNotes,
    InkAndShapes,
}

#[derive(Default)]
pub struct TocEditorState {
    pub open: bool,
    pub selected_id: Option<u64>,
    pub editing_id: Option<u64>,
    pub parent_id: Option<u64>,
    pub title_draft: String,
    pub page_draft: String,
    pub color_draft: Option<Rgba>,
    pub notes_kind_filter: NotesKindFilter,
    pub notes_color_filter: Option<Rgba>,
    pub note_template_menu: bool,
}

pub enum SidebarAction {
    JumpToPage(usize),
    SaveBookmark {
        edit_id: Option<u64>,
        parent_id: Option<u64>,
        title: String,
        page_index: usize,
        color: Option<Rgba>,
    },
    MoveBookmark {
        id: u64,
        delta: i32,
    },
    DeleteBookmark(u64),
    RequestThumb(usize),
    DeleteAnnotation(u64),
    ExportNotesMarkdown,
    ExportAnnotatedPages,
    FlattenAnnotations,
    ToggleHideAllAnnotations,
    OpenSignaturePad,
    ApplyRedactions,
    StripMetadata,
    OrganizePages(PageOrganizerOp),
    PickMergePdf {
        after_index: usize,
    },
}

/// Resizable Windows 11 Contents / Pages (Organizer) / Notes (Highlights Summary) / Security Side Pane.
#[allow(clippy::too_many_arguments)]
pub fn draw_sidebar_panel(
    ctx: &egui::Context,
    is_open: &mut bool,
    sidebar_width: &mut f32,
    active_tab: &mut SidebarTab,
    toc_editor: &mut TocEditorState,
    bookmarks: &[BookmarkEntry],
    annotations: &[Annotation],
    page_count: usize,
    current_page: usize,
    security: &PdfSecurityInfo,
    signatures: &[DigitalSignatureSummary],
    hide_all_annotations: bool,
    thumb_textures: &HashMap<usize, TextureHandle>,
    p: &FluentPalette,
    touch_mode: bool,
) -> Option<SidebarAction> {
    if !*is_open {
        return None;
    }

    let mut action = None;
    let p = *p;

    let panel_frame = egui::Frame::NONE
        .fill(p.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .inner_margin(Margin::ZERO);

    let panel_resp = egui::SidePanel::left("win11_contents_sidebar")
        .exact_width(sidebar_width.clamp(240.0, 540.0))
        .resizable(false)
        .frame(panel_frame)
        .show(ctx, |ui| {
            // 1. Clean 4-tab Segmented Bar: Contents | Pages | Notes | Security
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(8, 8))
                .show(ui, |ui| {
                    let total_w = ui.available_width();
                    let btn_w = ((total_w - 12.0) / 4.0).max(50.0);
                    let btn_h = if touch_mode { 35.0 } else { 29.0 };

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (tab, label) in [
                            (SidebarTab::Contents, "Contents"),
                            (SidebarTab::Pages, "Pages"),
                            (SidebarTab::Notes, "Notes"),
                            (SidebarTab::Security, "Info"),
                        ] {
                            let sel = *active_tab == tab;
                            let fill = if sel {
                                p.card_bg
                            } else {
                                p.control_bg.gamma_multiply(0.82)
                            };
                            let stroke = if sel {
                                Stroke::new(1.0_f32, p.border_strong)
                            } else {
                                Stroke::new(1.0_f32, p.border_subtle)
                            };
                            let text = if sel {
                                RichText::new(label).size(12.0).strong().color(p.text_primary)
                            } else {
                                RichText::new(label).size(12.0).color(p.text_secondary)
                            };
                            if ui
                                .add(
                                    egui::Button::new(text)
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(Vec2::new(btn_w, btn_h)),
                                )
                                .clicked()
                            {
                                *active_tab = tab;
                            }
                        }
                    });
                });

            match *active_tab {
                SidebarTab::Contents => {
                    let has_sel = toc_editor
                        .selected_id
                        .is_some_and(|sid| bookmarks.iter().any(|b| b.id == sid));

                    egui::Frame::NONE
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;

                                let add_btn = egui::Button::new(
                                    RichText::new(format!("{}  Add", icons::ADD))
                                        .size(12.0)
                                        .color(p.text_primary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(Vec2::new(56.0, if touch_mode { 34.0 } else { 28.0 }));
                                if ui
                                    .add(add_btn)
                                    .on_hover_text("Add color-tagged bookmark / section (Ctrl+D)")
                                    .clicked()
                                {
                                    toc_editor.open = true;
                                    toc_editor.editing_id = None;
                                    toc_editor.parent_id = None;
                                    toc_editor.title_draft = format!("Bookmark — Page {}", current_page + 1);
                                    toc_editor.page_draft = (current_page + 1).to_string();
                                    toc_editor.color_draft = Some(Rgba::TEAL_INK);
                                }

                                if toolbar_icon_btn(ui, icons::EDIT, false, has_sel, &p, touch_mode, "Edit bookmark")
                                    .clicked()
                                {
                                    if let Some(sid) = toc_editor.selected_id {
                                        if let Some(bm) = bookmarks.iter().find(|b| b.id == sid) {
                                            toc_editor.open = true;
                                            toc_editor.editing_id = Some(bm.id);
                                            toc_editor.parent_id = bm.parent_id;
                                            toc_editor.title_draft = bm.title.clone();
                                            toc_editor.page_draft = (bm.page_index + 1).to_string();
                                            toc_editor.color_draft = bm.color;
                                        }
                                    }
                                }
                                if toolbar_icon_btn(ui, icons::CHEVRON_UP, false, has_sel, &p, touch_mode, "Move up")
                                    .clicked()
                                {
                                    if let Some(sid) = toc_editor.selected_id {
                                        action = Some(SidebarAction::MoveBookmark { id: sid, delta: -1 });
                                    }
                                }
                                if toolbar_icon_btn(
                                    ui,
                                    icons::CHEVRON_DOWN,
                                    false,
                                    has_sel,
                                    &p,
                                    touch_mode,
                                    "Move down",
                                )
                                .clicked()
                                {
                                    if let Some(sid) = toc_editor.selected_id {
                                        action = Some(SidebarAction::MoveBookmark { id: sid, delta: 1 });
                                    }
                                }
                                if toolbar_icon_btn(ui, icons::TRASH, false, has_sel, &p, touch_mode, "Delete")
                                    .clicked()
                                {
                                    if let Some(sid) = toc_editor.selected_id {
                                        action = Some(SidebarAction::DeleteBookmark(sid));
                                        toc_editor.selected_id = None;
                                    }
                                }
                            });
                        });

                    if toc_editor.open {
                        egui::Frame::NONE
                            .fill(p.card_bg)
                            .stroke(Stroke::new(1.0_f32, p.accent))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(8))
                            .outer_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(if toc_editor.editing_id.is_some() {
                                        "Edit Bookmark / Section"
                                    } else {
                                        "New Color-Tagged Bookmark"
                                    })
                                    .size(12.0)
                                    .strong()
                                    .color(p.text_primary),
                                );
                                ui.add_space(4.0);
                                ui.add_sized(
                                    [ui.available_width(), 26.0],
                                    egui::TextEdit::singleline(&mut toc_editor.title_draft)
                                        .hint_text("Title (e.g. Cardiology High-Yield)..."),
                                );
                                ui.add_space(5.0);
                                // Color tag swatches
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Tag:").size(11.5).color(p.text_secondary));
                                    let none_sel = toc_editor.color_draft.is_none();
                                    let (nr, nresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                    ui.painter().circle_stroke(
                                        nr.center(),
                                        6.0,
                                        Stroke::new(if none_sel { 2.0_f32 } else { 1.0_f32 }, p.text_secondary),
                                    );
                                    if nresp.on_hover_text("No color tag").clicked() {
                                        toc_editor.color_draft = None;
                                    }
                                    for col in Rgba::FOLDER_PALETTE {
                                        let sel = toc_editor.color_draft == Some(col);
                                        let (sr, sresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        ui.painter().circle_filled(sr.center(), 6.0, col.opaque());
                                        if sel {
                                            ui.painter().circle_stroke(
                                                sr.center(),
                                                7.5,
                                                Stroke::new(1.5_f32, p.text_primary),
                                            );
                                        }
                                        if sresp.clicked() {
                                            toc_editor.color_draft = Some(col);
                                        }
                                    }
                                });
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Page:").size(12.0).color(p.text_secondary));
                                    ui.add_sized(
                                        [50.0, 24.0],
                                        egui::TextEdit::singleline(&mut toc_editor.page_draft),
                                    );
                                    ui.label(
                                        RichText::new(format!("/ {page_count}"))
                                            .size(11.5)
                                            .color(p.text_secondary),
                                    );
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Save").size(12.0).color(p.accent_text),
                                                )
                                                .fill(p.accent)
                                                .stroke(Stroke::NONE)
                                                .corner_radius(CornerRadius::same(4)),
                                            )
                                            .clicked()
                                        {
                                            let title = toc_editor.title_draft.trim().to_string();
                                            let pg = toc_editor
                                                .page_draft
                                                .trim()
                                                .parse::<usize>()
                                                .unwrap_or(1)
                                                .saturating_sub(1)
                                                .min(page_count.saturating_sub(1));
                                            if !title.is_empty() {
                                                action = Some(SidebarAction::SaveBookmark {
                                                    edit_id: toc_editor.editing_id,
                                                    parent_id: toc_editor.parent_id,
                                                    title,
                                                    page_index: pg,
                                                    color: toc_editor.color_draft,
                                                });
                                                toc_editor.open = false;
                                            }
                                        }
                                        if ui.button("Cancel").clicked() {
                                            toc_editor.open = false;
                                        }
                                    });
                                });
                            });
                    }

                    egui::ScrollArea::vertical()
                        .id_salt("win11_toc_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(Margin::symmetric(8, 8))
                                .show(ui, |ui| {
                                    if bookmarks.is_empty() {
                                        ui.add_space(32.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("No bookmarks or table of contents yet.")
                                                    .size(12.5)
                                                    .color(p.text_secondary),
                                            );
                                            ui.add_space(10.0);
                                            if ui
                                                .add(
                                                    egui::Button::new("+ Bookmark current page (Ctrl+D)")
                                                        .fill(p.card_bg)
                                                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                        .corner_radius(CornerRadius::same(5)),
                                                )
                                                .clicked()
                                            {
                                                toc_editor.open = true;
                                                toc_editor.editing_id = None;
                                                toc_editor.parent_id = None;
                                                toc_editor.title_draft =
                                                    format!("Bookmark — Page {}", current_page + 1);
                                                toc_editor.page_draft = (current_page + 1).to_string();
                                                toc_editor.color_draft = Some(Rgba::TEAL_INK);
                                            }
                                        });
                                    } else {
                                        let row_h = if touch_mode { 38.0 } else { 30.0 };
                                        for bm in bookmarks {
                                            let indent = (bm.depth as f32) * 14.0;
                                            let selected = toc_editor.selected_id == Some(bm.id);
                                            let (row_rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(ui.available_width(), row_h),
                                                Sense::click(),
                                            );
                                            let fill = if selected {
                                                p.control_active
                                            } else if resp.hovered() {
                                                p.control_hover
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            if fill != Color32::TRANSPARENT {
                                                ui.painter().rect_filled(row_rect, CornerRadius::same(5), fill);
                                            }
                                            if selected {
                                                let pill = Rect::from_min_size(
                                                    Pos2::new(row_rect.left() + 2.0, row_rect.center().y - 7.0),
                                                    Vec2::new(3.0, 14.0),
                                                );
                                                ui.painter().rect_filled(pill, CornerRadius::same(2), p.accent);
                                            }
                                            let mut text_left = row_rect.left() + 10.0 + indent;
                                            if let Some(col) = bm.color {
                                                ui.painter().circle_filled(
                                                    Pos2::new(text_left + 4.0, row_rect.center().y),
                                                    4.0,
                                                    col.opaque(),
                                                );
                                                text_left += 13.0;
                                            }
                                            let text_rect = Rect::from_min_max(
                                                Pos2::new(text_left, row_rect.top()),
                                                Pos2::new(row_rect.right() - 36.0, row_rect.bottom()),
                                            );
                                            ui.painter().with_clip_rect(text_rect).text(
                                                Pos2::new(text_rect.left(), row_rect.center().y),
                                                Align2::LEFT_CENTER,
                                                &bm.title,
                                                FontId::proportional(13.0),
                                                p.text_primary,
                                            );
                                            ui.painter().text(
                                                Pos2::new(row_rect.right() - 8.0, row_rect.center().y),
                                                Align2::RIGHT_CENTER,
                                                format!("p.{}", bm.page_index + 1),
                                                FontId::proportional(11.0),
                                                p.text_secondary,
                                            );
                                            if resp.clicked() {
                                                toc_editor.selected_id = Some(bm.id);
                                                action = Some(SidebarAction::JumpToPage(bm.page_index));
                                            }
                                            if resp.double_clicked() {
                                                toc_editor.open = true;
                                                toc_editor.editing_id = Some(bm.id);
                                                toc_editor.parent_id = bm.parent_id;
                                                toc_editor.title_draft = bm.title.clone();
                                                toc_editor.page_draft = (bm.page_index + 1).to_string();
                                                toc_editor.color_draft = bm.color;
                                            }
                                        }
                                    }
                                });
                        });
                }

                // ---- PAGES TAB + FULL PAGE ORGANIZER (#3) ----
                SidebarTab::Pages => {
                    egui::Frame::NONE
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("+ Note Page").size(11.5).color(p.text_primary))
                                            .fill(p.card_bg)
                                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                            .corner_radius(CornerRadius::same(5)),
                                    )
                                    .on_hover_text("Insert a Blank, Lined, or Grid XP-Pen note page after current page")
                                    .clicked()
                                {
                                    toc_editor.note_template_menu = !toc_editor.note_template_menu;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Merge PDF").size(11.5).color(p.text_primary))
                                            .fill(p.card_bg)
                                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                            .corner_radius(CornerRadius::same(5)),
                                    )
                                    .on_hover_text("Merge another PDF's pages after current page")
                                    .clicked()
                                {
                                    action = Some(SidebarAction::PickMergePdf {
                                        after_index: current_page,
                                    });
                                }
                                if toolbar_icon_btn(
                                    ui,
                                    icons::CHEVRON_UP,
                                    false,
                                    current_page > 0,
                                    &p,
                                    false,
                                    "Move current page earlier",
                                )
                                .clicked()
                                {
                                    action = Some(SidebarAction::OrganizePages(PageOrganizerOp::MovePage {
                                        from: current_page,
                                        to: current_page - 1,
                                    }));
                                }
                                if toolbar_icon_btn(
                                    ui,
                                    icons::CHEVRON_DOWN,
                                    false,
                                    current_page + 1 < page_count,
                                    &p,
                                    false,
                                    "Move current page later",
                                )
                                .clicked()
                                {
                                    action = Some(SidebarAction::OrganizePages(PageOrganizerOp::MovePage {
                                        from: current_page,
                                        to: current_page + 1,
                                    }));
                                }
                                if toolbar_icon_btn(
                                    ui,
                                    icons::ROTATE,
                                    false,
                                    page_count > 0,
                                    &p,
                                    false,
                                    "Permanently rotate current page 90° CW",
                                )
                                .clicked()
                                {
                                    action = Some(SidebarAction::OrganizePages(PageOrganizerOp::RotatePageCw {
                                        page_index: current_page,
                                    }));
                                }
                                if toolbar_icon_btn(
                                    ui,
                                    icons::TRASH,
                                    false,
                                    page_count > 1,
                                    &p,
                                    false,
                                    "Delete current page from PDF",
                                )
                                .clicked()
                                {
                                    action = Some(SidebarAction::OrganizePages(PageOrganizerOp::DeletePage {
                                        page_index: current_page,
                                    }));
                                }
                            });

                            if toc_editor.note_template_menu {
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Paper:").size(11.0).color(p.text_secondary));
                                    for (lbl, tmpl) in [
                                        ("Blank", PageNoteTemplate::Blank),
                                        ("Lined", PageNoteTemplate::Lined),
                                        ("Grid", PageNoteTemplate::Grid),
                                    ] {
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new(lbl).size(11.5).color(p.accent_text))
                                                    .fill(p.accent)
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(4)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::OrganizePages(
                                                PageOrganizerOp::InsertNotePage {
                                                    after_index: current_page,
                                                    template: tmpl,
                                                },
                                            ));
                                            toc_editor.note_template_menu = false;
                                        }
                                    }
                                });
                            }
                        });

                    egui::ScrollArea::vertical()
                        .id_salt("win11_pages_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(10.0);
                            let mut requested = 0usize;
                            for idx in 0..page_count {
                                let is_cur = idx == current_page;
                                ui.vertical_centered(|ui| {
                                    let thumb_size = Vec2::new(148.0, 196.0);
                                    let (rect, resp) = ui.allocate_exact_size(thumb_size, Sense::click());
                                    if ui.is_rect_visible(rect) {
                                        ui.painter().rect_filled(rect, CornerRadius::same(5), Color32::WHITE);
                                        if let Some(tex) = thumb_textures.get(&idx) {
                                            ui.painter().image(
                                                tex.id(),
                                                rect.shrink(1.0),
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                        } else {
                                            if requested < 3 && action.is_none() {
                                                action = Some(SidebarAction::RequestThumb(idx));
                                                requested += 1;
                                            }
                                            ui.painter().text(
                                                rect.center(),
                                                Align2::CENTER_CENTER,
                                                format!("Page {}", idx + 1),
                                                FontId::proportional(12.0),
                                                p.text_secondary,
                                            );
                                        }
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(5),
                                            Stroke::new(
                                                if is_cur { 2.0_f32 } else { 1.0_f32 },
                                                if is_cur { p.accent } else { p.border_subtle },
                                            ),
                                            egui::StrokeKind::Outside,
                                        );
                                    }
                                    if resp.clicked() {
                                        action = Some(SidebarAction::JumpToPage(idx));
                                    }
                                    resp.context_menu(|ui| {
                                        if idx > 0 && ui.button("Move page up").clicked() {
                                            action = Some(SidebarAction::OrganizePages(PageOrganizerOp::MovePage {
                                                from: idx,
                                                to: idx - 1,
                                            }));
                                            ui.close_menu();
                                        }
                                        if idx + 1 < page_count && ui.button("Move page down").clicked() {
                                            action = Some(SidebarAction::OrganizePages(PageOrganizerOp::MovePage {
                                                from: idx,
                                                to: idx + 1,
                                            }));
                                            ui.close_menu();
                                        }
                                        if ui.button("Rotate 90° clockwise").clicked() {
                                            action = Some(SidebarAction::OrganizePages(
                                                PageOrganizerOp::RotatePageCw { page_index: idx },
                                            ));
                                            ui.close_menu();
                                        }
                                        if ui.button("Insert lined note page after").clicked() {
                                            action = Some(SidebarAction::OrganizePages(
                                                PageOrganizerOp::InsertNotePage {
                                                    after_index: idx,
                                                    template: PageNoteTemplate::Lined,
                                                },
                                            ));
                                            ui.close_menu();
                                        }
                                        if page_count > 1
                                            && ui.button(RichText::new("Delete page").color(p.danger)).clicked()
                                        {
                                            action = Some(SidebarAction::OrganizePages(
                                                PageOrganizerOp::DeletePage { page_index: idx },
                                            ));
                                            ui.close_menu();
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!("{}", idx + 1))
                                            .size(11.5)
                                            .color(if is_cur { p.accent } else { p.text_secondary }),
                                    );
                                    ui.add_space(10.0);
                                });
                            }
                        });
                }

                // ---- NOTES TAB — ANNOTATIONS & HIGHLIGHTS SUMMARY + EXPORT (#1) ----
                SidebarTab::Notes => {
                    let active_annots: Vec<&Annotation> = annotations
                        .iter()
                        .filter(|a| !a.is_deleted && !matches!(a.kind, AnnotationKind::SavedNative { .. }))
                        .collect();

                    // Collect unique colors currently used across annotations for instant filter dots
                    let mut used_colors: Vec<Rgba> = Vec::new();
                    for a in &active_annots {
                        if let Some(c) = a.color() {
                            let op = c.with_alpha(255);
                            if !used_colors.iter().any(|u| u.r == op.r && u.g == op.g && u.b == op.b) {
                                used_colors.push(op);
                            }
                        }
                    }

                    egui::Frame::NONE
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{} annotations", active_annots.len()))
                                        .size(12.0)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add_enabled(
                                            !active_annots.is_empty(),
                                            egui::Button::new(
                                                RichText::new(format!("{} Export .md", icons::EXPORT))
                                                    .size(11.5)
                                                    .color(p.accent_text),
                                            )
                                            .fill(p.accent)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(5)),
                                        )
                                        .on_hover_text("Export highlights, underlines & notes to Markdown")
                                        .clicked()
                                    {
                                        action = Some(SidebarAction::ExportNotesMarkdown);
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            // Kind filter chips
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                for (flt, lbl) in [
                                    (NotesKindFilter::All, "All"),
                                    (NotesKindFilter::Highlights, "Highlights"),
                                    (NotesKindFilter::Underlines, "Underlines"),
                                    (NotesKindFilter::TextAndNotes, "Notes"),
                                    (NotesKindFilter::InkAndShapes, "Ink"),
                                ] {
                                    let sel = toc_editor.notes_kind_filter == flt;
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(lbl).size(11.0).color(if sel {
                                                p.accent_text
                                            } else {
                                                p.text_secondary
                                            }))
                                            .fill(if sel { p.accent } else { p.card_bg })
                                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                            .corner_radius(CornerRadius::same(10)),
                                        )
                                        .clicked()
                                    {
                                        toc_editor.notes_kind_filter = flt;
                                    }
                                }
                            });

                            if !used_colors.is_empty() {
                                ui.add_space(5.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                    let all_c = toc_editor.notes_color_filter.is_none();
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("All colors").size(10.5).color(if all_c {
                                                p.text_primary
                                            } else {
                                                p.text_secondary
                                            }))
                                            .fill(if all_c { p.control_active } else { Color32::TRANSPARENT })
                                            .corner_radius(CornerRadius::same(8)),
                                        )
                                        .clicked()
                                    {
                                        toc_editor.notes_color_filter = None;
                                    }
                                    for c in &used_colors {
                                        let sel = toc_editor
                                            .notes_color_filter
                                            .is_some_and(|fc| fc.r == c.r && fc.g == c.g && fc.b == c.b);
                                        let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        ui.painter().circle_filled(cr.center(), 6.0, c.opaque());
                                        if sel {
                                            ui.painter().circle_stroke(
                                                cr.center(),
                                                7.5,
                                                Stroke::new(1.8_f32, p.accent),
                                            );
                                        }
                                        if cresp.on_hover_text(c.color_name()).clicked() {
                                            toc_editor.notes_color_filter = if sel { None } else { Some(*c) };
                                        }
                                    }
                                });
                            }
                        });

                    let mut filtered_annots: Vec<&Annotation> = active_annots
                        .into_iter()
                        .filter(|a| match toc_editor.notes_kind_filter {
                            NotesKindFilter::All => true,
                            NotesKindFilter::Highlights => matches!(
                                a.kind,
                                AnnotationKind::Highlight { .. } | AnnotationKind::FreehandHighlight { .. }
                            ),
                            NotesKindFilter::Underlines => matches!(
                                a.kind,
                                AnnotationKind::Underline { .. } | AnnotationKind::FreehandUnderline { .. }
                            ),
                            NotesKindFilter::TextAndNotes => matches!(
                                a.kind,
                                AnnotationKind::FreeText { .. } | AnnotationKind::StickyNote { .. }
                            ),
                            NotesKindFilter::InkAndShapes => matches!(
                                a.kind,
                                AnnotationKind::Ink { .. }
                                    | AnnotationKind::Shape { .. }
                                    | AnnotationKind::ImageStamp { .. }
                            ),
                        })
                        .filter(|a| {
                            if let Some(fc) = toc_editor.notes_color_filter {
                                a.color().is_some_and(|c| c.r == fc.r && c.g == fc.g && c.b == fc.b)
                            } else {
                                true
                            }
                        })
                        .collect();
                    filtered_annots.sort_by_key(|a| (a.page_index, a.id));

                    egui::ScrollArea::vertical()
                        .id_salt("win11_notes_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::NONE
                                .inner_margin(Margin::symmetric(8, 8))
                                .show(ui, |ui| {
                                    if filtered_annots.is_empty() {
                                        ui.add_space(28.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(icon_text(icons::NOTE, 26.0, p.text_secondary));
                                            ui.add_space(8.0);
                                            ui.label(
                                                RichText::new("No matching highlights or notes yet.")
                                                    .size(12.5)
                                                    .color(p.text_secondary),
                                            );
                                            ui.label(
                                                RichText::new("Highlight, underline, or write notes to collect them here.")
                                                    .size(11.5)
                                                    .color(p.text_secondary.gamma_multiply(0.8)),
                                            );
                                        });
                                    } else {
                                        for a in filtered_annots {
                                            let bar_col = a.color().map(|c| c.opaque()).unwrap_or(p.accent);
                                            let frame_resp = egui::Frame::NONE
                                                .fill(p.card_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(7))
                                                .inner_margin(Margin {
                                                    left: 12,
                                                    right: 8,
                                                    top: 7,
                                                    bottom: 7,
                                                })
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(a.kind_label())
                                                                .size(11.0)
                                                                .strong()
                                                                .color(bar_col),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!("· p.{}", a.page_index + 1))
                                                                .size(11.0)
                                                                .color(p.text_secondary),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |ui| {
                                                                if ui
                                                                    .add(
                                                                        egui::Button::new(icon_text(
                                                                            icons::TRASH,
                                                                            11.0,
                                                                            p.text_secondary,
                                                                        ))
                                                                        .frame(false),
                                                                    )
                                                                    .on_hover_text("Delete annotation")
                                                                    .clicked()
                                                                {
                                                                    action = Some(SidebarAction::DeleteAnnotation(a.id));
                                                                }
                                                            },
                                                        );
                                                    });
                                                    let txt = a.summary_text();
                                                    let preview: String = txt.chars().take(120).collect();
                                                    ui.label(
                                                        RichText::new(preview).size(12.0).color(p.text_primary),
                                                    );
                                                });
                                            // Colored left accent stripe
                                            let r = frame_resp.response.rect;
                                            let stripe = Rect::from_min_size(
                                                Pos2::new(r.left() + 3.0, r.top() + 5.0),
                                                Vec2::new(3.5, (r.height() - 10.0).max(8.0)),
                                            );
                                            ui.painter().rect_filled(stripe, CornerRadius::same(2), bar_col);

                                            let click_resp = ui.interact(
                                                r,
                                                ui.id().with(("note_jump", a.id)),
                                                Sense::click(),
                                            );
                                            if click_resp.clicked() && action.is_none() {
                                                action = Some(SidebarAction::JumpToPage(a.page_index));
                                            }
                                            ui.add_space(6.0);
                                        }
                                    }
                                });
                        });
                }

                // ---- SECURITY & DOCUMENT INFO TAB ----
                SidebarTab::Security => {
                    egui::ScrollArea::vertical()
                        .id_salt("win11_security_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::NONE.inner_margin(Margin::same(12)).show(ui, |ui| {
                                ui.label(
                                    RichText::new("Security & Permissions")
                                        .size(13.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add_space(8.0);
                                egui::Frame::NONE
                                    .fill(p.card_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        for (label, allowed) in [
                                            ("Print", security.can_print),
                                            ("Copy text", security.can_copy),
                                            ("Annotate", security.can_annotate),
                                            ("Modify document", security.can_modify),
                                        ] {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{label}:"))
                                                        .size(12.0)
                                                        .strong()
                                                        .color(p.text_primary),
                                                );
                                                ui.label(
                                                    RichText::new(if allowed { "Allowed" } else { "Restricted" })
                                                        .size(12.0)
                                                        .color(if allowed { p.indexed_green } else { p.danger }),
                                                );
                                            });
                                        }
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "File: {} · {} pages · Live on disk",
                                                format_bytes(security.file_bytes),
                                                security.page_count,
                                            ))
                                            .size(11.5)
                                            .color(p.text_secondary),
                                        );
                                    });

                                // Privacy, Redaction & Study Export Actions (#13, #14, #15)
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new("Privacy, Redaction & Signatures")
                                        .size(13.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add_space(6.0);
                                let pending_redactions = annotations
                                    .iter()
                                    .filter(|a| !a.is_deleted && matches!(a.kind, AnnotationKind::Redaction { applied: false, .. }))
                                    .count();
                                egui::Frame::NONE
                                    .fill(p.card_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 6.0;
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!(
                                                        "{}  {}",
                                                        if hide_all_annotations { icons::EYE } else { icons::EYE_OFF },
                                                        if hide_all_annotations { "Show All Annotations" } else { "Hide All Annotations (Quiz)" }
                                                    ))
                                                    .size(12.0)
                                                    .color(p.text_primary),
                                                )
                                                .fill(p.control_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::ToggleHideAllAnnotations);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("{}  XP-Pen / Image Signatures...", icons::SIGNATURE))
                                                        .size(12.0)
                                                        .color(p.text_primary),
                                                )
                                                .fill(p.control_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::OpenSignaturePad);
                                        }
                                        if pending_redactions > 0 {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "{}  Apply {} Permanent Redaction(s)",
                                                            icons::REDACT,
                                                            pending_redactions
                                                        ))
                                                        .size(12.0)
                                                        .color(Color32::WHITE),
                                                    )
                                                    .fill(p.danger)
                                                    .stroke(Stroke::NONE)
                                                    .corner_radius(CornerRadius::same(6))
                                                    .min_size(Vec2::new(ui.available_width(), 30.0)),
                                                )
                                                .clicked()
                                            {
                                                action = Some(SidebarAction::ApplyRedactions);
                                            }
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("{}  Export Annotated/Bookmarked Pages...", icons::EXPORT))
                                                        .size(12.0)
                                                        .color(p.text_primary),
                                                )
                                                .fill(p.control_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::ExportAnnotatedPages);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("{}  Flatten Annotations into Copy...", icons::SAVE_AS))
                                                        .size(12.0)
                                                        .color(p.text_primary),
                                                )
                                                .fill(p.control_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::FlattenAnnotations);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("{}  Strip All PDF Metadata...", icons::SHIELD))
                                                        .size(12.0)
                                                        .color(p.text_primary),
                                                )
                                                .fill(p.control_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(ui.available_width(), 28.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(SidebarAction::StripMetadata);
                                        }
                                    });

                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(format!("Digital Signatures ({})", signatures.len()))
                                        .size(13.5)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add_space(4.0);
                                if signatures.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.label(icon_text(
                                            if security.is_encrypted { icons::LOCK } else { icons::UNLOCK },
                                            14.0,
                                            p.accent,
                                        ));
                                        ui.label(
                                            RichText::new(if security.is_encrypted {
                                                "Password-protected PDF · No cryptographic signatures"
                                            } else {
                                                "No cryptographic signatures embedded"
                                            })
                                            .size(12.0)
                                            .color(p.text_secondary),
                                        );
                                    });
                                } else {
                                    for sig in signatures {
                                        egui::Frame::NONE
                                            .fill(p.card_bg)
                                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                            .corner_radius(CornerRadius::same(7))
                                            .inner_margin(Margin::same(8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.label(icon_text(icons::SHIELD, 13.0, p.indexed_green));
                                                    ui.label(
                                                        RichText::new(format!("Signature #{}", sig.index + 1))
                                                            .strong()
                                                            .size(12.0)
                                                            .color(p.text_primary),
                                                    );
                                                });
                                                ui.label(RichText::new(&sig.reason).size(11.5).color(p.text_primary));
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {} · {}",
                                                        sig.signing_date,
                                                        sig.permission,
                                                        format_bytes(sig.byte_len as u64)
                                                    ))
                                                    .size(10.5)
                                                    .color(p.text_secondary),
                                                );
                                            });
                                        ui.add_space(5.0);
                                    }
                                }
                            });
                        });
                }
            }
        });

    // Invisible 6px drag-to-resize splitter along right edge of side pane
    let panel_rect = panel_resp.response.rect;
    let splitter_rect = Rect::from_min_max(
        Pos2::new(panel_rect.right() - 4.0, panel_rect.top()),
        Pos2::new(panel_rect.right() + 4.0, panel_rect.bottom()),
    );
    let splitter_id = egui::Id::new("win11_sidebar_splitter");
    let splitter_resp = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, splitter_id));
    let drag_resp = egui::Area::new(splitter_id)
        .fixed_pos(splitter_rect.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| ui.allocate_rect(splitter_rect, Sense::drag()))
        .inner;

    if drag_resp.hovered() || drag_resp.dragged() {
        ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        splitter_resp.line_segment(
            [Pos2::new(panel_rect.right(), panel_rect.top()), Pos2::new(panel_rect.right(), panel_rect.bottom())],
            Stroke::new(2.0_f32, p.accent),
        );
    }
    if drag_resp.dragged() {
        *sidebar_width = (*sidebar_width + drag_resp.drag_delta().x).clamp(240.0, 540.0);
    }

    action
}
