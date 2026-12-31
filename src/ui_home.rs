//! Aesthetic, Decluttered Windows 11 Home Library with Virtual PDF Folders!
//!
//! Virtual Folders organize your opened/recent PDF cards cleanly inside Rust PDF Reader
//! WITHOUT moving or altering your live PDF files on disk.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, Vec2,
};

use crate::library::{LibraryEntry, LibraryStore};
use crate::models::{format_bytes, Rgba};
use crate::win11_style::{
    accent_pill_button, fluent_acrylic_frame, icon_text, icons, paint_pdf_badge_icon, FluentPalette,
};

/// Active folder filter in the left rail of the Home library.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HomeFolderFilter {
    #[default]
    All,
    Pinned,
    Unfiled,
    Folder(String),
}

/// Interactive UI state for Home virtual folders, drag-and-drop & card actions.
#[derive(Default)]
pub struct HomeUiState {
    pub filter: HomeFolderFilter,
    pub creating_folder: bool,
    pub new_folder_name: String,
    pub new_folder_color_idx: usize,
    pub renaming_folder_id: Option<String>,
    pub rename_draft: String,
    /// Currently dragged PDF entry ID (drop onto any folder in the left rail to file!).
    pub dragging_entry_id: Option<String>,
    /// Open "Move to folder / Card options" popup for a specific entry ID.
    pub card_menu_entry_id: Option<String>,
    pub card_menu_pos: Pos2,
    pub header_more_open: bool,
}

pub enum HomeAction {
    OpenFileDialog,
    OpenPath(PathBuf),
    OpenWelcomeGuide,
    TogglePin(String),
    RemoveEntry(String),
    RevealInExplorer(PathBuf),
    RefreshLive,
    ClearRecent,
    CreateFolder { name: String, color: Rgba },
    RenameFolder { id: String, name: String },
    DeleteFolder(String),
    MoveEntryToFolder { entry_id: String, folder_id: Option<String> },
}

#[allow(clippy::too_many_arguments)]
pub fn draw_home_ui(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    app_logo: &TextureHandle,
    library: &LibraryStore,
    cover_textures: &mut HashMap<String, TextureHandle>,
    home_search: &mut String,
    home_ui: &mut HomeUiState,
    p: &FluentPalette,
    touch_mode: bool,
    status_msg: &str,
) -> Option<HomeAction> {
    let mut action: Option<HomeAction> = None;
    let p = *p;

    // If user selected a folder that was deleted, fall back to All
    if let HomeFolderFilter::Folder(ref fid) = home_ui.filter {
        if !library.folders.iter().any(|f| &f.id == fid) {
            home_ui.filter = HomeFolderFilter::All;
        }
    }

    let entries = &library.entries;
    let query = home_search.trim().to_lowercase();

    let filtered: Vec<&LibraryEntry> = entries
        .iter()
        .filter(|e| match &home_ui.filter {
            HomeFolderFilter::All => true,
            HomeFolderFilter::Pinned => e.pinned,
            HomeFolderFilter::Unfiled => e.folder_id.is_none(),
            HomeFolderFilter::Folder(fid) => e.folder_id.as_deref() == Some(fid.as_str()),
        })
        .filter(|e| {
            query.is_empty()
                || e.title.to_lowercase().contains(&query)
                || e.path.to_lowercase().contains(&query)
        })
        .collect();

    let avail_w = ui.available_width();
    let show_rail = avail_w >= 640.0;
    let rail_w = if show_rail { 226.0 } else { 0.0 };

    // Clean top gallery header bar (airy, calm, zero shortcut clutter!)
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 28,
            right: 28,
            top: 20,
            bottom: 14,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Transparent crystalline-moon logo + clean title
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().image(
                    app_logo.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Rust Pdf")
                            .size(21.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new("Native Windows 11 · DirectX GPU · Live PDF Library")
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Tidy overflow menu ("...") for Refresh / Guide / Clear recent
                    let more_h = if touch_mode { 40.0 } else { 35.0 };
                    let more_resp = ui
                        .add(
                            egui::Button::new(icon_text(icons::MORE, 15.0, p.text_primary))
                                .fill(p.card_bg)
                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(36.0, more_h)),
                        )
                        .on_hover_text("Library actions");
                    if more_resp.clicked() {
                        home_ui.header_more_open = !home_ui.header_more_open;
                    }
                    if home_ui.header_more_open {
                        let pop_pos = Pos2::new((more_resp.rect.right() - 210.0).max(12.0), more_resp.rect.bottom() + 6.0);
                        egui::Area::new(egui::Id::new("home_header_more_menu"))
                            .fixed_pos(pop_pos)
                            .order(egui::Order::Foreground)
                            .show(ctx, |ui| {
                                fluent_acrylic_frame(&p, 10, 6, 6).show(ui, |ui| {
                                    ui.set_width(198.0);
                                    if home_menu_row(ui, icons::ROTATE, "Refresh live files", &p) {
                                        action = Some(HomeAction::RefreshLive);
                                        home_ui.header_more_open = false;
                                    }
                                    if home_menu_row(ui, icons::LIBRARY, "Open Built-in Guide", &p) {
                                        action = Some(HomeAction::OpenWelcomeGuide);
                                        home_ui.header_more_open = false;
                                    }
                                    ui.separator();
                                    if home_menu_row(ui, icons::TRASH, "Clear unfiled recents", &p) {
                                        action = Some(HomeAction::ClearRecent);
                                        home_ui.header_more_open = false;
                                    }
                                });
                            });
                        if ctx.input(|i| i.pointer.primary_pressed()) && !more_resp.hovered() {
                            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                                let menu_r = Rect::from_min_size(pop_pos, Vec2::new(210.0, 140.0));
                                if !menu_r.contains(pos) {
                                    home_ui.header_more_open = false;
                                }
                            }
                        }
                    }

                    ui.add_space(6.0);
                    if accent_pill_button(ui, icons::OPEN, "Open PDF", &p, touch_mode).clicked() {
                        action = Some(HomeAction::OpenFileDialog);
                    }

                    ui.add_space(14.0);
                    // Sleek rounded search pill (kept cleanly sized so logo & title breathe!)
                    let search_w = (avail_w * 0.28).clamp(180.0, 320.0);
                    egui::Frame::NONE
                        .fill(p.card_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(18))
                        .inner_margin(Margin::symmetric(12, 0))
                        .show(ui, |ui| {
                            ui.set_min_size(Vec2::new(search_w, more_h));
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.label(icon_text(icons::SEARCH, 13.0, p.text_secondary));
                                ui.add_space(4.0);
                                ui.add_sized(
                                    [search_w - 38.0, more_h - 6.0],
                                    egui::TextEdit::singleline(home_search)
                                        .frame(false)
                                        .hint_text("Search your PDFs..."),
                                );
                                if !home_search.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(icon_text(icons::CANCEL, 10.0, p.text_secondary))
                                                .frame(false),
                                        )
                                        .clicked()
                                {
                                    home_search.clear();
                                }
                            });
                        });
                });
            });
        });

    // Subtle hairline separator under header
    let sep_y = ui.cursor().top();
    ui.painter().line_segment(
        [Pos2::new(ui.min_rect().left() + 28.0, sep_y), Pos2::new(ui.max_rect().right() - 28.0, sep_y)],
        Stroke::new(1.0_f32, p.border_subtle.gamma_multiply(0.8)),
    );
    ui.add_space(12.0);

    // Main Two-Pane Gallery Area: Left Virtual Folders Rail + Right Airy PDF Grid
    let pointer_released = ctx.input(|i| i.pointer.primary_released());
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let body_h = (ui.available_height() - 14.0).max(260.0);

    ui.horizontal_top(|ui| {
        ui.add_space(24.0);

        // ---- LEFT VIRTUAL FOLDERS RAIL (explicit vertical layout inside horizontal_top!) ----
        if show_rail {
            ui.allocate_ui_with_layout(
                Vec2::new(rail_w, body_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::NONE
                        .fill(p.card_bg.gamma_multiply(if p.is_dark { 0.85 } else { 0.92 }))
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(rail_w - 22.0);
                            ui.set_min_height((body_h - 22.0).max(220.0));
                            ui.vertical(|ui| {
                                ui.set_width(rail_w - 22.0);

                    let total_cnt = entries.len();
                    let pinned_cnt = entries.iter().filter(|e| e.pinned).count();
                    let unfiled_cnt = entries.iter().filter(|e| e.folder_id.is_none()).count();

                    // Built-in Smart Views
                    if draw_folder_nav_item(
                        ui,
                        icons::LIBRARY,
                        p.accent,
                        "All PDFs",
                        total_cnt,
                        home_ui.filter == HomeFolderFilter::All,
                        false,
                        &p,
                    ) {
                        home_ui.filter = HomeFolderFilter::All;
                    }
                    if draw_folder_nav_item(
                        ui,
                        icons::PIN,
                        Rgba::ORANGE_NOTE.opaque(),
                        "Pinned",
                        pinned_cnt,
                        home_ui.filter == HomeFolderFilter::Pinned,
                        false,
                        &p,
                    ) {
                        home_ui.filter = HomeFolderFilter::Pinned;
                    }
                    let unfiled_resp = draw_folder_drop_target(
                        ui,
                        icons::PAGE,
                        p.text_secondary,
                        "Unfiled",
                        unfiled_cnt,
                        home_ui.filter == HomeFolderFilter::Unfiled,
                        home_ui.dragging_entry_id.is_some(),
                        &p,
                    );
                    if unfiled_resp.clicked() {
                        home_ui.filter = HomeFolderFilter::Unfiled;
                    }
                    if pointer_released {
                        if let (Some(drag_id), Some(pos)) = (&home_ui.dragging_entry_id, pointer_pos) {
                            if unfiled_resp.rect.contains(pos) {
                                action = Some(HomeAction::MoveEntryToFolder {
                                    entry_id: drag_id.clone(),
                                    folder_id: None,
                                });
                            }
                        }
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // "FOLDERS" Header + "+ New" button
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("FOLDERS")
                                .size(10.5)
                                .strong()
                                .color(p.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(icon_text(icons::FOLDER_ADD, 13.5, p.accent))
                                        .frame(false),
                                )
                                .on_hover_text("Create a virtual folder to organize your PDFs")
                                .clicked()
                            {
                                home_ui.creating_folder = !home_ui.creating_folder;
                                home_ui.new_folder_name.clear();
                            }
                        });
                    });
                    ui.add_space(4.0);

                    // Inline Create Folder Box
                    if home_ui.creating_folder {
                        egui::Frame::NONE
                            .fill(p.canvas_bg)
                            .stroke(Stroke::new(1.0_f32, p.accent))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                let te = ui.add_sized(
                                    [ui.available_width(), 26.0],
                                    egui::TextEdit::singleline(&mut home_ui.new_folder_name)
                                        .hint_text("Folder name (e.g. Medicine)"),
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    for (ci, col) in Rgba::FOLDER_PALETTE.iter().enumerate() {
                                        let sel = home_ui.new_folder_color_idx == ci;
                                        let (sr, sresp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        ui.painter().circle_filled(sr.center(), 6.5, col.opaque());
                                        if sel {
                                            ui.painter().circle_stroke(sr.center(), 8.0, Stroke::new(1.5_f32, p.text_primary));
                                        }
                                        if sresp.clicked() {
                                            home_ui.new_folder_color_idx = ci;
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                ui.horizontal(|ui| {
                                    if (ui
                                        .add(
                                            egui::Button::new(RichText::new("Create").size(11.5).color(p.accent_text))
                                                .fill(p.accent)
                                                .stroke(Stroke::NONE)
                                                .corner_radius(CornerRadius::same(5)),
                                        )
                                        .clicked()
                                        || enter)
                                        && !home_ui.new_folder_name.trim().is_empty()
                                    {
                                        let col = Rgba::FOLDER_PALETTE
                                            [home_ui.new_folder_color_idx % Rgba::FOLDER_PALETTE.len()];
                                        action = Some(HomeAction::CreateFolder {
                                            name: home_ui.new_folder_name.trim().to_string(),
                                            color: col,
                                        });
                                        home_ui.creating_folder = false;
                                        home_ui.new_folder_name.clear();
                                    }
                                    if ui.small_button("Cancel").clicked() {
                                        home_ui.creating_folder = false;
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }

                    // User's Custom Virtual Folders
                    if library.folders.is_empty() && !home_ui.creating_folder {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Click + above to group books by subject (e.g. Medicine, Step 1, Notes).")
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("home_folders_scroll")
                            .max_height((ui.available_height() - 62.0).max(100.0))
                            .show(ui, |ui| {
                                for folder in &library.folders {
                                    let count = entries
                                        .iter()
                                        .filter(|e| e.folder_id.as_deref() == Some(folder.id.as_str()))
                                        .count();
                                    let active = home_ui.filter == HomeFolderFilter::Folder(folder.id.clone());

                                    if home_ui.renaming_folder_id.as_deref() == Some(folder.id.as_str()) {
                                        ui.horizontal(|ui| {
                                            let te = ui.add_sized(
                                                [ui.available_width() - 42.0, 24.0],
                                                egui::TextEdit::singleline(&mut home_ui.rename_draft),
                                            );
                                            if ui.small_button("OK").clicked()
                                                || (te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                            {
                                                action = Some(HomeAction::RenameFolder {
                                                    id: folder.id.clone(),
                                                    name: home_ui.rename_draft.trim().to_string(),
                                                });
                                                home_ui.renaming_folder_id = None;
                                            }
                                        });
                                        continue;
                                    }

                                    let resp = draw_folder_drop_target(
                                        ui,
                                        icons::FOLDER,
                                        folder.color.opaque(),
                                        &folder.name,
                                        count,
                                        active,
                                        home_ui.dragging_entry_id.is_some(),
                                        &p,
                                    );
                                    if resp.clicked() {
                                        home_ui.filter = HomeFolderFilter::Folder(folder.id.clone());
                                    }
                                    if resp.double_clicked() {
                                        home_ui.renaming_folder_id = Some(folder.id.clone());
                                        home_ui.rename_draft = folder.name.clone();
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("Rename folder").clicked() {
                                            home_ui.renaming_folder_id = Some(folder.id.clone());
                                            home_ui.rename_draft = folder.name.clone();
                                            ui.close_menu();
                                        }
                                        if ui
                                            .button(RichText::new("Delete folder (keeps PDFs)").color(p.danger))
                                            .clicked()
                                        {
                                            action = Some(HomeAction::DeleteFolder(folder.id.clone()));
                                            ui.close_menu();
                                        }
                                    });
                                    // Accept dropped PDF card onto this folder!
                                    if pointer_released {
                                        if let (Some(drag_id), Some(pos)) = (&home_ui.dragging_entry_id, pointer_pos) {
                                            if resp.rect.contains(pos) {
                                                action = Some(HomeAction::MoveEntryToFolder {
                                                    entry_id: drag_id.clone(),
                                                    folder_id: Some(folder.id.clone()),
                                                });
                                            }
                                        }
                                    }
                                }
                            });
                    }

                    // Calm bottom note explaining virtual folders don't move disk files
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Drag any PDF card onto a folder to organize. Live files stay untouched on disk.")
                            .size(10.5)
                            .color(p.text_secondary.gamma_multiply(0.8)),
                    );
                            });
                        });
                },
            );

            ui.add_space(18.0);
        }

        // ---- RIGHT AIRY PDF GALLERY (explicit vertical layout inside horizontal_top!) ----
        let right_w = (ui.available_width() - 24.0).max(260.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, body_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("win11_home_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let grid_w = (right_w - 14.0).max(240.0);
                        ui.set_max_width(grid_w);

                // Calm "Continue Reading" Hero Card (#26) for the most recent live book!
                if home_ui.filter == HomeFolderFilter::All && query.is_empty() {
                    if let Some(hero) = entries.iter().find(|e| e.exists_on_disk) {
                        if let Some(ha) = draw_continue_reading_hero(
                            ctx,
                            ui,
                            library,
                            cover_textures,
                            hero,
                            &p,
                            grid_w,
                            touch_mode,
                        ) {
                            action = Some(ha);
                        }
                        ui.add_space(18.0);
                    }
                }

                // Active Section Title + Count + Subtle Live Status
                let section_title = match &home_ui.filter {
                    HomeFolderFilter::All => "All PDFs".to_string(),
                    HomeFolderFilter::Pinned => "Pinned PDFs".to_string(),
                    HomeFolderFilter::Unfiled => "Unfiled PDFs".to_string(),
                    HomeFolderFilter::Folder(fid) => library
                        .folder_name(Some(fid.as_str()))
                        .unwrap_or("Folder")
                        .to_string(),
                };

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&section_title)
                            .size(17.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(p.card_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}", filtered.len()))
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                        });
                    if !status_msg.is_empty() && !status_msg.starts_with("Ready") {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(status_msg).size(11.5).color(p.text_secondary));
                        });
                    }
                });
                ui.add_space(14.0);

                if filtered.is_empty() {
                    egui::Frame::NONE
                        .fill(p.card_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(32, 42))
                        .show(ui, |ui| {
                            ui.set_width(grid_w);
                            ui.vertical_centered(|ui| {
                                ui.label(icon_text(icons::FOLDER, 34.0, p.text_secondary));
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(if entries.is_empty() {
                                        "Your PDF library is ready"
                                    } else {
                                        "No PDFs in this folder yet"
                                    })
                                    .size(15.5)
                                    .strong()
                                    .color(p.text_primary),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(if entries.is_empty() {
                                        "Open a PDF or drop one anywhere on this window to start reading live from disk."
                                    } else {
                                        "Drag any PDF card from All PDFs onto this folder, or use the folder menu on a card."
                                    })
                                    .size(12.5)
                                    .color(p.text_secondary),
                                );
                                ui.add_space(16.0);
                                if entries.is_empty() {
                                    ui.horizontal(|ui| {
                                        if accent_pill_button(ui, icons::OPEN, "Open PDF", &p, touch_mode).clicked() {
                                            action = Some(HomeAction::OpenFileDialog);
                                        }
                                        ui.add_space(8.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Open Built-in Guide")
                                                        .size(13.0)
                                                        .color(p.text_primary),
                                                )
                                                .fill(p.card_bg)
                                                .stroke(Stroke::new(1.0_f32, p.border_strong))
                                                .corner_radius(CornerRadius::same(8))
                                                .min_size(Vec2::new(150.0, 35.0)),
                                            )
                                            .clicked()
                                        {
                                            action = Some(HomeAction::OpenWelcomeGuide);
                                        }
                                    });
                                }
                            });
                        });
                } else {
                    let card_w = 214.0_f32;
                    let card_h = 286.0_f32;
                    let gap = 16.0_f32;
                    let cols = ((grid_w + gap) / (card_w + gap)).floor().max(1.0) as usize;

                    for row in filtered.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
                            for entry in row {
                                if let Some(a) = draw_gallery_book_card(
                                    ctx,
                                    ui,
                                    library,
                                    cover_textures,
                                    home_ui,
                                    entry,
                                    &p,
                                    card_w,
                                    card_h,
                                ) {
                                    action = Some(a);
                                }
                            }
                        });
                        ui.add_space(gap);
                    }
                }
                ui.add_space(28.0);
                    });
            },
        );
    });

    // Floating drag-ghost pill when dragging a PDF card to a folder
    if let Some(ref drag_id) = home_ui.dragging_entry_id {
        if let Some(pos) = pointer_pos {
            let name = entries
                .iter()
                .find(|e| &e.id == drag_id)
                .map(|e| e.title.as_str())
                .unwrap_or("PDF");
            egui::Area::new(egui::Id::new("home_drag_ghost"))
                .fixed_pos(pos + Vec2::new(14.0, 10.0))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(&p, 8, 10, 6).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(icon_text(icons::FOLDER, 13.0, p.accent));
                            ui.label(
                                RichText::new(format!("Move \"{name}\" to folder"))
                                    .size(12.0)
                                    .strong()
                                    .color(p.text_primary),
                            );
                        });
                    });
                });
        }
        if pointer_released {
            home_ui.dragging_entry_id = None;
        }
    }

    // Floating Card Options & "Move to Folder" Popover Menu
    if let Some(menu_entry_id) = home_ui.card_menu_entry_id.clone() {
        if let Some(entry) = entries.iter().find(|e| e.id == menu_entry_id) {
            let screen = ctx.screen_rect();
            let menu_w = 228.0_f32;
            let pos = Pos2::new(
                home_ui.card_menu_pos.x.clamp(12.0, (screen.right() - menu_w - 12.0).max(12.0)),
                home_ui.card_menu_pos.y.clamp(12.0, (screen.bottom() - 280.0).max(12.0)),
            );
            let mut close_menu = false;
            let menu_resp = egui::Area::new(egui::Id::new("home_card_folder_menu"))
                .fixed_pos(pos)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    fluent_acrylic_frame(&p, 10, 6, 6).show(ui, |ui| {
                        ui.set_width(menu_w - 12.0);
                        ui.label(
                            RichText::new("Move to folder")
                                .size(11.0)
                                .strong()
                                .color(p.text_secondary),
                        );
                        ui.add_space(2.0);
                        // Unfiled option
                        let is_unfiled = entry.folder_id.is_none();
                        if home_folder_pick_row(ui, "Unfiled (no folder)", p.text_secondary, is_unfiled, &p) {
                            action = Some(HomeAction::MoveEntryToFolder {
                                entry_id: entry.id.clone(),
                                folder_id: None,
                            });
                            close_menu = true;
                        }
                        for folder in &library.folders {
                            let is_here = entry.folder_id.as_deref() == Some(folder.id.as_str());
                            if home_folder_pick_row(ui, &folder.name, folder.color.opaque(), is_here, &p) {
                                action = Some(HomeAction::MoveEntryToFolder {
                                    entry_id: entry.id.clone(),
                                    folder_id: Some(folder.id.clone()),
                                });
                                close_menu = true;
                            }
                        }
                        if library.folders.is_empty() {
                            if home_menu_row(ui, icons::FOLDER_ADD, "+ Create a folder...", &p) {
                                home_ui.creating_folder = true;
                                close_menu = true;
                            }
                        }
                        ui.separator();
                        if home_menu_row(
                            ui,
                            icons::PIN,
                            if entry.pinned { "Unpin from top" } else { "Pin to top" },
                            &p,
                        ) {
                            action = Some(HomeAction::TogglePin(entry.id.clone()));
                            close_menu = true;
                        }
                        if home_menu_row(ui, icons::OPEN, "Reveal in File Explorer", &p) {
                            action = Some(HomeAction::RevealInExplorer(PathBuf::from(&entry.path)));
                            close_menu = true;
                        }
                        if home_menu_row(ui, icons::TRASH, "Remove from library", &p) {
                            action = Some(HomeAction::RemoveEntry(entry.id.clone()));
                            close_menu = true;
                        }
                    });
                });

            if close_menu
                || (ctx.input(|i| i.pointer.primary_pressed())
                    && ctx
                        .input(|i| i.pointer.interact_pos())
                        .is_some_and(|pt| !menu_resp.response.rect.contains(pt)))
                || ctx.input(|i| i.key_pressed(egui::Key::Escape))
            {
                home_ui.card_menu_entry_id = None;
            }
        } else {
            home_ui.card_menu_entry_id = None;
        }
    }

    action
}

fn draw_folder_nav_item(
    ui: &mut egui::Ui,
    glyph: &str,
    icon_col: Color32,
    label: &str,
    count: usize,
    active: bool,
    drop_hover: bool,
    p: &FluentPalette,
) -> bool {
    draw_folder_drop_target(ui, glyph, icon_col, label, count, active, drop_hover, p).clicked()
}

#[allow(clippy::too_many_arguments)]
fn draw_folder_drop_target(
    ui: &mut egui::Ui,
    glyph: &str,
    icon_col: Color32,
    label: &str,
    count: usize,
    active: bool,
    is_dragging_pdf: bool,
    p: &FluentPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    let hovered = resp.hovered();
    let drop_hi = is_dragging_pdf && hovered;

    let fill = if drop_hi {
        p.accent.gamma_multiply(0.22)
    } else if active {
        p.control_active
    } else if hovered {
        p.control_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    if drop_hi {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    } else if active {
        let bar = Rect::from_min_size(Pos2::new(rect.left() + 3.0, rect.center().y - 7.0), Vec2::new(3.0, 14.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
    }

    ui.painter().text(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(13.5, FontFamily::Name("FluentIcons".into())),
        icon_col,
    );

    let text_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 32.0, rect.top()),
        Pos2::new(rect.right() - 34.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(text_clip).text(
        Pos2::new(text_clip.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if active { p.text_primary } else { p.text_secondary },
    );

    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{count}"),
        FontId::proportional(11.5),
        p.text_secondary,
    );

    resp
}

fn home_menu_row(ui: &mut egui::Ui, glyph: &str, label: &str, p: &FluentPalette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.control_hover);
    }
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(12.5, FontFamily::Name("FluentIcons".into())),
        p.text_secondary,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        p.text_primary,
    );
    resp.clicked()
}

fn home_folder_pick_row(
    ui: &mut egui::Ui,
    label: &str,
    dot_col: Color32,
    selected: bool,
    p: &FluentPalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 27.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.control_hover);
    }
    ui.painter().circle_filled(Pos2::new(rect.left() + 13.0, rect.center().y), 4.5, dot_col);
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        p.text_primary,
    );
    if selected {
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            icons::CHECK,
            FontId::new(11.0, FontFamily::Name("FluentIcons".into())),
            p.accent,
        );
    }
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn draw_gallery_book_card(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    library: &LibraryStore,
    cover_textures: &mut HashMap<String, TextureHandle>,
    home_ui: &mut HomeUiState,
    entry: &LibraryEntry,
    p: &FluentPalette,
    card_w: f32,
    card_h: f32,
) -> Option<HomeAction> {
    // Lazily load cached PNG cover thumbnail
    if !cover_textures.contains_key(&entry.id) {
        let cover_path = library.cover_path(&entry.id);
        if cover_path.exists() {
            if let Ok(bytes) = std::fs::read(&cover_path) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    let tex = ctx.load_texture(format!("cover_{}", entry.id), ci, egui::TextureOptions::LINEAR);
                    cover_textures.insert(entry.id.clone(), tex);
                }
            }
        }
    }

    let mut action = None;
    let (base_rect, card_resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click_and_drag());
    let hovered = card_resp.hovered()
        || ctx
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|pt| base_rect.contains(pt));
    // Gentle Fluent elevation lift on hover (#26)
    let card_rect = base_rect.translate(Vec2::new(0.0, if hovered { -2.5 } else { 0.0 }));

    if card_resp.drag_started() {
        home_ui.dragging_entry_id = Some(entry.id.clone());
    }

    // Soft gallery card elevation shadow
    let shadow_alpha = if hovered {
        if p.is_dark { 95 } else { 30 }
    } else if p.is_dark {
        48
    } else {
        12
    };
    ui.painter().rect_filled(
        card_rect.translate(Vec2::new(0.0, if hovered { 4.0 } else { 2.0 })),
        CornerRadius::same(12),
        Color32::from_black_alpha(shadow_alpha),
    );

    // Outer card surface
    ui.painter().rect_filled(card_rect, CornerRadius::same(12), p.card_bg);

    // Top cover preview gallery stage (184px)
    let preview_h = 184.0_f32;
    let preview_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_w, preview_h));
    ui.painter().rect_filled(
        preview_rect,
        CornerRadius {
            nw: 12,
            ne: 12,
            sw: 0,
            se: 0,
        },
        p.card_preview_bg,
    );

    // Crisp vertical page cover thumbnail
    if let Some(tex) = cover_textures.get(&entry.id) {
        let sz = tex.size_vec2();
        let avail = Vec2::new(card_w - 46.0, preview_h - 22.0);
        let scale = (avail.x / sz.x.max(1.0)).min(avail.y / sz.y.max(1.0));
        let draw_sz = sz * scale;
        let img_rect = Rect::from_center_size(preview_rect.center(), draw_sz);
        ui.painter().rect_filled(
            img_rect.translate(Vec2::new(0.0, 3.0)),
            CornerRadius::same(3),
            Color32::from_black_alpha(38),
        );
        ui.painter().rect_filled(img_rect, CornerRadius::same(3), Color32::WHITE);
        ui.painter().image(
            tex.id(),
            img_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let placeholder = Rect::from_center_size(preview_rect.center(), Vec2::new(96.0, 132.0));
        ui.painter().rect_filled(placeholder, CornerRadius::same(4), p.card_bg);
        paint_pdf_badge_icon(ui.painter(), Rect::from_center_size(placeholder.center(), Vec2::splat(40.0)));
    }

    // Subtle reading progress bar along bottom edge of thumbnail stage!
    if entry.page_count > 1 {
        let prog = ((entry.last_page + 1) as f32 / entry.page_count as f32).clamp(0.02, 1.0);
        let bar_y = preview_rect.bottom() - 3.0;
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(preview_rect.left(), bar_y), Vec2::new(card_w, 3.0)),
            CornerRadius::ZERO,
            p.border_subtle.gamma_multiply(0.55),
        );
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(preview_rect.left(), bar_y), Vec2::new(card_w * prog, 3.0)),
            CornerRadius::ZERO,
            p.accent,
        );
    }

    // Missing-file indicator only when file is actually missing (keeps live cards clean & uncluttered!)
    if !entry.exists_on_disk {
        let badge_rect = Rect::from_min_size(preview_rect.min + Vec2::new(10.0, 10.0), Vec2::new(62.0, 20.0));
        ui.painter().rect_filled(badge_rect, CornerRadius::same(10), p.danger);
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            "Missing",
            FontId::proportional(10.5),
            Color32::WHITE,
        );
    } else if let Some(fname) = library.folder_name(entry.folder_id.as_deref()) {
        // Subtle aesthetic folder chip on top-left when filed!
        let fcol = library
            .folder_color(entry.folder_id.as_deref())
            .unwrap_or(Rgba::TEAL_INK)
            .opaque();
        let chip_w = (fname.len() as f32 * 6.4 + 22.0).clamp(48.0, 118.0);
        let chip_rect = Rect::from_min_size(preview_rect.min + Vec2::new(9.0, 9.0), Vec2::new(chip_w, 21.0));
        ui.painter().rect_filled(
            chip_rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(24, 26, 30, 195),
        );
        ui.painter().circle_filled(Pos2::new(chip_rect.left() + 9.0, chip_rect.center().y), 3.5, fcol);
        ui.painter()
            .with_clip_rect(chip_rect.shrink2(Vec2::new(14.0, 0.0)))
            .text(
                Pos2::new(chip_rect.left() + 17.0, chip_rect.center().y),
                Align2::LEFT_CENTER,
                fname,
                FontId::proportional(10.5),
                Color32::WHITE,
            );
    }

    // Hover-revealed (or pinned) sleek floating Pin & Folder/Menu buttons on top-right
    let menu_center = Pos2::new(preview_rect.right() - 20.0, preview_rect.top() + 20.0);
    let pin_center = Pos2::new(preview_rect.right() - 50.0, preview_rect.top() + 20.0);
    let btn_r = 12.5_f32;
    let menu_rect = Rect::from_center_size(menu_center, Vec2::splat(btn_r * 2.0));
    let pin_rect = Rect::from_center_size(pin_center, Vec2::splat(btn_r * 2.0));

    let menu_resp = ui.interact(menu_rect, ui.id().with(("fmenu", &entry.id)), Sense::click());
    let pin_resp = ui.interact(pin_rect, ui.id().with(("pin", &entry.id)), Sense::click());

    if hovered || entry.pinned {
        let pin_bg = if entry.pinned {
            p.accent
        } else if pin_resp.hovered() {
            Color32::from_rgba_unmultiplied(40, 44, 50, 235)
        } else {
            Color32::from_rgba_unmultiplied(30, 32, 36, 185)
        };
        ui.painter().circle_filled(pin_center, btn_r, pin_bg);
        ui.painter().text(
            pin_center,
            Align2::CENTER_CENTER,
            icons::PIN,
            FontId::new(11.0, FontFamily::Name("FluentIcons".into())),
            if entry.pinned { p.accent_text } else { Color32::WHITE },
        );
    }

    if hovered || home_ui.card_menu_entry_id.as_deref() == Some(entry.id.as_str()) {
        let menu_bg = if menu_resp.hovered() {
            p.accent
        } else {
            Color32::from_rgba_unmultiplied(30, 32, 36, 195)
        };
        ui.painter().circle_filled(menu_center, btn_r, menu_bg);
        ui.painter().text(
            menu_center,
            Align2::CENTER_CENTER,
            icons::FOLDER,
            FontId::new(11.0, FontFamily::Name("FluentIcons".into())),
            if menu_resp.hovered() { p.accent_text } else { Color32::WHITE },
        );
    }

    // Bottom footer: clean title + concise metadata
    let footer_rect = Rect::from_min_max(
        Pos2::new(card_rect.left() + 13.0, preview_rect.bottom() + 11.0),
        Pos2::new(card_rect.right() - 13.0, card_rect.bottom() - 10.0),
    );

    let display_name = std::path::Path::new(&entry.path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| entry.title.clone());

    let title_galley = ui.painter().layout(
        display_name,
        FontId::proportional(13.5),
        p.text_primary,
        footer_rect.width(),
    );
    let title_h = title_galley.size().y.min(36.0);
    ui.painter()
        .with_clip_rect(Rect::from_min_size(footer_rect.min, Vec2::new(footer_rect.width(), 38.0)))
        .galley(footer_rect.min, title_galley, p.text_primary);

    let pct = if entry.page_count > 0 {
        (((entry.last_page + 1) as f32 / entry.page_count as f32) * 100.0).round() as usize
    } else {
        0
    };
    let meta = format!(
        "{} pp · {} · p.{} ({}%)",
        entry.page_count,
        format_bytes(entry.file_bytes),
        entry.last_page + 1,
        pct
    );
    ui.painter().text(
        Pos2::new(footer_rect.left(), footer_rect.top() + title_h + 7.0),
        Align2::LEFT_TOP,
        meta,
        FontId::proportional(11.0),
        p.text_secondary,
    );

    // Crisp outer card border (highlights cleanly on hover)
    ui.painter().rect_stroke(
        card_rect,
        CornerRadius::same(12),
        Stroke::new(
            1.0_f32,
            if hovered { p.accent.gamma_multiply(0.75) } else { p.border_subtle },
        ),
        egui::StrokeKind::Inside,
    );

    if pin_resp
        .on_hover_text(if entry.pinned { "Unpin" } else { "Pin to top" })
        .clicked()
    {
        action = Some(HomeAction::TogglePin(entry.id.clone()));
    } else if menu_resp
        .on_hover_text("Move to folder / Options")
        .clicked()
    {
        home_ui.card_menu_entry_id = Some(entry.id.clone());
        home_ui.card_menu_pos = Pos2::new(menu_rect.left() - 180.0, menu_rect.bottom() + 4.0);
    } else if card_resp.secondary_clicked() {
        home_ui.card_menu_entry_id = Some(entry.id.clone());
        home_ui.card_menu_pos = card_resp.interact_pointer_pos().unwrap_or(card_rect.center());
    } else if card_resp.clicked() {
        action = Some(HomeAction::OpenPath(PathBuf::from(&entry.path)));
    }

    action
}

/// Calm "Continue Reading" Hero Card with circular progress ring & 1-click Resume (#26).
#[allow(clippy::too_many_arguments)]
fn draw_continue_reading_hero(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    library: &LibraryStore,
    cover_textures: &mut HashMap<String, TextureHandle>,
    entry: &LibraryEntry,
    p: &FluentPalette,
    grid_w: f32,
    touch_mode: bool,
) -> Option<HomeAction> {
    if !cover_textures.contains_key(&entry.id) {
        let cover_path = library.cover_path(&entry.id);
        if cover_path.exists() {
            if let Ok(bytes) = std::fs::read(&cover_path) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    let tex = ctx.load_texture(format!("cover_{}", entry.id), ci, egui::TextureOptions::LINEAR);
                    cover_textures.insert(entry.id.clone(), tex);
                }
            }
        }
    }

    let mut action = None;
    let prog = if entry.page_count > 0 {
        ((entry.last_page + 1) as f32 / entry.page_count as f32).clamp(0.02, 1.0)
    } else {
        0.0
    };
    let pct = (prog * 100.0).round() as usize;

    egui::Frame::NONE
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width((grid_w - 32.0).max(200.0));
            ui.horizontal(|ui| {
                // Crisp book cover preview
                let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::new(66.0, 88.0), Sense::click());
                ui.painter().rect_filled(
                    cov_r.translate(Vec2::new(0.0, 2.5)),
                    CornerRadius::same(5),
                    Color32::from_black_alpha(if p.is_dark { 75 } else { 24 }),
                );
                ui.painter().rect_filled(cov_r, CornerRadius::same(5), Color32::WHITE);
                if let Some(tex) = cover_textures.get(&entry.id) {
                    ui.painter().image(
                        tex.id(),
                        cov_r,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    paint_pdf_badge_icon(ui.painter(), cov_r.shrink(12.0));
                }
                if cov_resp.clicked() {
                    action = Some(HomeAction::OpenPath(PathBuf::from(&entry.path)));
                }

                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("CONTINUE READING")
                            .size(10.5)
                            .strong()
                            .color(p.accent),
                    );
                    ui.add_space(2.0);
                    let display_name = std::path::Path::new(&entry.path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| entry.title.clone());
                    ui.label(
                        RichText::new(display_name)
                            .size(16.5)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(format!(
                            "Page {} of {}  ·  {}  ·  {}% completed",
                            entry.last_page + 1,
                            entry.page_count.max(1),
                            format_bytes(entry.file_bytes),
                            pct
                        ))
                        .size(12.0)
                        .color(p.text_secondary),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_pill_button(
                        ui,
                        icons::PLAY,
                        &format!("Resume p.{}", entry.last_page + 1),
                        p,
                        touch_mode,
                    )
                    .clicked()
                    {
                        action = Some(HomeAction::OpenPath(PathBuf::from(&entry.path)));
                    }

                    ui.add_space(12.0);
                    // Clean vector circular completion ring (#26)
                    let (ring_r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    let center = ring_r.center();
                    let radius = 20.0_f32;
                    ui.painter().circle_stroke(
                        center,
                        radius,
                        Stroke::new(3.5_f32, p.border_subtle.gamma_multiply(0.8)),
                    );
                    let steps = ((prog * 36.0).ceil() as usize).max(2);
                    let arc_pts: Vec<Pos2> = (0..=steps)
                        .map(|i| {
                            let t = (i as f32 / steps as f32) * prog;
                            let a = -std::f32::consts::FRAC_PI_2 + t * std::f32::consts::TAU;
                            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                        })
                        .collect();
                    ui.painter().add(egui::Shape::line(arc_pts, Stroke::new(3.5_f32, p.accent)));
                    ui.painter().text(
                        center,
                        Align2::CENTER_CENTER,
                        format!("{pct}%"),
                        FontId::proportional(11.0),
                        p.text_primary,
                    );
                });
            });
        });

    action
}
