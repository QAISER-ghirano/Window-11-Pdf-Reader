use std::collections::HashMap;
use std::time::Instant;

use egui::{
    Align2, Area, Color32, CornerRadius, FontFamily, FontId, Id, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, TextureHandle, Vec2,
};

use crate::models::{
    apply_pressure_curve, arrow_wings, compute_text_snap_quads, constrain_shape_end,
    extract_selected_text, smooth_ink_stroke, smooth_ink_stroke_weighted, Annotation,
    AnnotationKind, AppPrefs, CharBox, ContextAction, ContextMenuConfig, ContextMenuItem,
    DragHandle, FormFieldInfo, FormFieldKind, HighlighterMode, LinkDest, PageLink, PdfPt, PdfRect,
    Rgba, ShapeKind, TextFontFamily, Tool, ZoomFitMode,
};
use crate::pdf_engine::SearchHit;
use crate::win11_style::{
    commandbar_divider, fluent_acrylic_frame, icon_text, icons, toolbar_icon_btn, FluentPalette,
};
use crate::win_pen::{pen_snapshot, InputDevice};

/// Currently selected text range on a PDF page (from PDFium vector text OR Windows 11 OCR!).
#[derive(Debug, Clone, Default)]
pub struct TextSelection {
    pub page: usize,
    pub text: String,
    pub quads: Vec<PdfRect>,
}

/// Active mouse, XP-Pen stylus, or touchscreen gesture on a PDF page.
#[derive(Debug, Clone)]
pub enum ActiveDrag {
    None,
    TouchPan {
        last_screen: Pos2,
    },
    TextSelect {
        page: usize,
        start: PdfPt,
        current: PdfPt,
    },
    StylusErase,
    HighlightSnap {
        page: usize,
        start: PdfPt,
        current: PdfPt,
        fallback_points: Vec<PdfPt>,
    },
    FreehandHighlight {
        page: usize,
        points: Vec<PdfPt>,
    },
    UnderlineSnap {
        page: usize,
        start: PdfPt,
        current: PdfPt,
        fallback_points: Vec<PdfPt>,
    },
    FreehandUnderline {
        page: usize,
        start: PdfPt,
        points: Vec<PdfPt>,
    },
    Ink {
        page: usize,
        points: Vec<PdfPt>,
        pressures: Vec<f32>,
        last_time: Instant,
        used_pen_tool2: bool,
    },
    Shape {
        page: usize,
        kind: ShapeKind,
        start: PdfPt,
        current: PdfPt,
    },
    Redact {
        page: usize,
        start: PdfPt,
        current: PdfPt,
    },
    Callout {
        page: usize,
        anchor: PdfPt,
        current: PdfPt,
    },
    MoveOrResize {
        annot_id: u64,
        handle: DragHandle,
        last_pt: PdfPt,
        recorded_undo: bool,
    },
}

/// Long-press touch tracker for opening the context menu on touchscreens.
#[derive(Default)]
pub struct LongPressTracker {
    pub started_at: Option<Instant>,
    pub start_pos: Pos2,
    pub page: usize,
    pub pdf_pt: PdfPt,
    pub triggered: bool,
}

/// Floating XP-Pen Radial Quick-Wheel state (#4).
#[derive(Default)]
pub struct RadialWheelState {
    pub open: bool,
    pub center: Pos2,
}

/// Live state for the resizable & editable right-click / long-press context menu.
#[derive(Default)]
pub struct ContextMenuState {
    pub open: bool,
    pub screen_pos: Pos2,
    pub pdf_page: usize,
    pub pdf_pt: PdfPt,
    pub hit_annot_id: Option<u64>,
    pub hit_is_freetext: bool,
    pub hit_can_recolor: bool,
    pub hit_is_highlight: bool,
    pub editor_open: bool,
    pub new_label: String,
    pub new_stamp: String,
}

/// Events emitted by the viewport & floating Fluent controls.
pub enum ReaderEvent {
    AddAnnotation(Annotation, String),
    EraseAt(usize, PdfPt),
    SelectAnnotation(Option<u64>),
    EditExistingFreeText(u64),
    RecolorAnnotation(u64, Rgba),
    RecordUndo(String),
    MoveOrResizeAnnot {
        id: u64,
        handle: DragHandle,
        dx: f32,
        dy: f32,
    },
    DeleteAnnotation(u64),
    StartWriteText(usize, PdfPt),
    CommitWriteText,
    RunContextAction(ContextAction, usize, PdfPt),
    ContextConfigChanged,
    PrefsChanged,
    SelectTool(Tool),
    ZoomIn,
    ZoomOut,
    ResetZoom,
    SetFitMode(ZoomFitMode),
    PanScroll(Vec2),
    SetTextSelection(Option<TextSelection>),
    CopySelectedText,
    HighlightSelectedText,
    UnderlineSelectedText,
    ReadAloudSelectedText,
    DefineSelectedText(Pos2),
    ToggleStickyNote(u64),
    OpenSignaturePad,
    ClickLink(LinkDest),
}

fn font_id_for_freetext(family: TextFontFamily, size: f32) -> FontId {
    match family {
        TextFontFamily::Sans => FontId::proportional(size),
        TextFontFamily::Serif => FontId::new(size, FontFamily::Name("Serif".into())),
        TextFontFamily::Mono => FontId::monospace(size),
    }
}

/// Paints live vector overlays (underlines, ink, rich shapes, rich FreeText, StickyNotes, pasted
/// images, clickable link hover hints, search hits, Read Aloud glow, live drag preview & XP-Pen nib).
#[allow(clippy::too_many_arguments)]
pub fn paint_page_annotations(
    ctx: &egui::Context,
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    page_idx: usize,
    annotations: &[Annotation],
    page_chars: Option<&[CharBox]>,
    page_links: &[PageLink],
    selected_id: Option<u64>,
    editing_freetext_id: Option<u64>,
    search_hits: &[SearchHit],
    search_cursor: usize,
    text_selection: Option<&TextSelection>,
    read_aloud_rects: Option<&[PdfRect]>,
    active_drag: &ActiveDrag,
    active_tool: Tool,
    prefs: &AppPrefs,
    bitmap_has_baked_highlights: bool,
    image_textures: &mut HashMap<u64, TextureHandle>,
) {
    // 1. Search highlight boxes
    for (hi, hit) in search_hits.iter().enumerate() {
        if hit.page_index != page_idx {
            continue;
        }
        let fill = if hi == search_cursor {
            Color32::from_rgba_unmultiplied(255, 145, 0, 125)
        } else {
            Color32::from_rgba_unmultiplied(255, 235, 59, 95)
        };
        for r in &hit.rects {
            painter.rect_filled(r.to_screen(origin, scale, page_w, page_h, rot), CornerRadius::same(2), fill);
        }
    }

    // 1b. Read Aloud active sentence highlight
    if let Some(ra_rects) = read_aloud_rects {
        let ra_fill = Color32::from_rgba_unmultiplied(0, 168, 181, 68);
        let ra_stroke = Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(0, 107, 118, 175));
        for r in ra_rects {
            let sr = r.to_screen(origin, scale, page_w, page_h, rot);
            painter.rect_filled(sr, CornerRadius::same(3), ra_fill);
            painter.rect_stroke(sr, CornerRadius::same(3), ra_stroke, egui::StrokeKind::Outside);
        }
    }

    // 1c. Committed Text Selection
    if let Some(sel) = text_selection {
        if sel.page == page_idx {
            let sel_fill = Color32::from_rgba_unmultiplied(0, 120, 215, 76);
            for q in &sel.quads {
                painter.rect_filled(
                    q.to_screen(origin, scale, page_w, page_h, rot),
                    CornerRadius::same(2),
                    sel_fill,
                );
            }
        }
    }

    // 2. Live annotations (respects 1-click Hide All Annotations toggle for active recall #15!)
    for annot in annotations {
        if prefs.hide_all_annotations || annot.is_deleted || annot.page_index != page_idx {
            continue;
        }
        match &annot.kind {
            AnnotationKind::Highlight { quads, color, .. } => {
                if !bitmap_has_baked_highlights {
                    let temp_fill = Color32::from_rgba_unmultiplied(color.r, color.g, color.b, 84);
                    for q in quads {
                        let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                        let rr = ((sr.height() * 0.34).clamp(3.0, 9.0)) as u8;
                        painter.rect_filled(sr, CornerRadius::same(rr), temp_fill);
                    }
                }
                if active_tool == Tool::Eraser {
                    for q in quads {
                        let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                        let rr = ((sr.height() * 0.34).clamp(3.0, 9.0)) as u8;
                        painter.rect_stroke(
                            sr,
                            CornerRadius::same(rr),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(239, 68, 68, 130)),
                            egui::StrokeKind::Outside,
                        );
                    }
                } else if selected_id == Some(annot.id) {
                    for q in quads {
                        let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                        let rr = ((sr.height() * 0.34).clamp(3.0, 9.0)) as u8;
                        painter.rect_stroke(
                            sr,
                            CornerRadius::same(rr),
                            Stroke::new(1.4_f32, Color32::from_rgb(96, 205, 255)),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
            AnnotationKind::FreehandHighlight { points, color, width } => {
                if !bitmap_has_baked_highlights && points.len() >= 2 {
                    let screen_pts: Vec<Pos2> = points
                        .iter()
                        .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                        .collect();
                    let col = Color32::from_rgba_unmultiplied(color.r, color.g, color.b, 78);
                    painter.add(egui::Shape::line(
                        screen_pts,
                        Stroke::new((width * scale).max(6.0), col),
                    ));
                } else if active_tool == Tool::Eraser {
                    let sr = annot.bounds().to_screen(origin, scale, page_w, page_h, rot);
                    painter.rect_stroke(
                        sr,
                        CornerRadius::same(5),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(239, 68, 68, 130)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
            AnnotationKind::Underline {
                quads,
                color,
                thickness,
                ..
            } => {
                let sw = (*thickness * scale).max(1.4);
                let col = color.to_color32();
                for q in quads {
                    let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                    let y = (sr.bottom() - (sw * 0.45).min(2.0)).max(sr.top() + 2.0);
                    let p0 = Pos2::new(sr.left() + 1.0, y);
                    let p1 = Pos2::new(sr.right() - 1.0, y);
                    painter.line_segment([p0, p1], Stroke::new(sw, col));
                    // Rounded smooth caps
                    painter.circle_filled(p0, sw * 0.48, col);
                    painter.circle_filled(p1, sw * 0.48, col);
                    if active_tool == Tool::Eraser {
                        painter.rect_stroke(
                            sr,
                            CornerRadius::same(2),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(239, 68, 68, 135)),
                            egui::StrokeKind::Outside,
                        );
                    } else if selected_id == Some(annot.id) {
                        painter.rect_stroke(
                            sr.expand(1.5),
                            CornerRadius::same(3),
                            Stroke::new(1.2_f32, Color32::from_rgb(96, 205, 255)),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
            }
            AnnotationKind::FreehandUnderline {
                points,
                color,
                thickness,
            } => {
                if points.len() >= 2 {
                    let sw = (*thickness * scale).max(1.4);
                    let col = color.to_color32();
                    let screen_pts: Vec<Pos2> = points
                        .iter()
                        .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                        .collect();
                    painter.add(egui::Shape::line(screen_pts.clone(), Stroke::new(sw, col)));
                    if let (Some(&first), Some(&last)) = (screen_pts.first(), screen_pts.last()) {
                        painter.circle_filled(first, sw * 0.48, col);
                        painter.circle_filled(last, sw * 0.48, col);
                    }
                }
            }
            AnnotationKind::Ink {
                points,
                pressures,
                color,
                width,
            } => {
                paint_variable_width_ink(
                    painter,
                    origin,
                    scale,
                    page_w,
                    page_h,
                    rot,
                    points,
                    pressures,
                    color.to_color32(),
                    *width,
                    prefs.stylus.pressure_sensitivity,
                );
            }
            AnnotationKind::Shape {
                kind,
                start,
                end,
                stroke,
                width,
                fill,
                dashed,
                opacity,
            } => {
                paint_shape_rich(
                    painter,
                    origin,
                    scale,
                    page_w,
                    page_h,
                    rot,
                    *kind,
                    *start,
                    *end,
                    *stroke,
                    *width,
                    *fill,
                    *dashed,
                    *opacity,
                );
            }
            AnnotationKind::FreeText {
                rect,
                text,
                color,
                font_size,
                bold,
                italic,
                font_family,
                bg_color,
            } => {
                if editing_freetext_id == Some(annot.id) {
                    continue;
                }
                let sr = rect.to_screen(origin, scale, page_w, page_h, rot);
                if let Some(bg) = bg_color {
                    painter.rect_filled(sr.expand(3.0), CornerRadius::same(5), bg.to_color32());
                }
                let fid = font_id_for_freetext(*font_family, (*font_size * scale).max(8.0));
                let fg = color.to_color32();
                let base_pos = sr.left_top() + Vec2::new(3.0, 2.0);
                // Crisp faux-bold double pass & subtle italic indicator when styled
                if *italic {
                    painter.rect_filled(
                        Rect::from_min_size(Pos2::new(sr.left(), sr.top() + 3.0), Vec2::new(2.0, (sr.height() - 6.0).max(8.0))),
                        CornerRadius::same(1),
                        fg.gamma_multiply(0.45),
                    );
                }
                painter.text(base_pos, Align2::LEFT_TOP, text, fid.clone(), fg);
                if *bold {
                    painter.text(base_pos + Vec2::new(0.65, 0.0), Align2::LEFT_TOP, text, fid, fg);
                }
            }
            AnnotationKind::StickyNote { pos, text, color, expanded } => {
                let r = PdfRect::new(pos.x, pos.y, 24.0, 24.0).to_screen(origin, scale, page_w, page_h, rot);
                // Compact sleek Windows 11 Sticky Note pin (never covers diagrams when collapsed! #16)
                painter.circle_filled(
                    r.center() + Vec2::new(0.0, 1.5),
                    (r.width() * 0.52).clamp(9.0, 16.0),
                    Color32::from_black_alpha(45),
                );
                painter.circle_filled(
                    r.center(),
                    (r.width() * 0.50).clamp(9.0, 15.0),
                    color.to_color32(),
                );
                painter.circle_stroke(
                    r.center(),
                    (r.width() * 0.50).clamp(9.0, 15.0),
                    Stroke::new(1.2_f32, Color32::WHITE),
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    icons::NOTE,
                    FontId::new((12.0 * scale).clamp(9.5, 16.0), FontFamily::Name("FluentIcons".into())),
                    Color32::WHITE,
                );
                // Subtle hover preview tooltip when collapsed
                let hover_open = ctx
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|hp| r.expand(4.0).contains(hp));
                if !*expanded && hover_open && !text.trim().is_empty() {
                    let preview: String = text.chars().take(120).collect();
                    let tip = Rect::from_min_size(r.right_top() + Vec2::new(8.0, -4.0), Vec2::new(204.0, 56.0));
                    painter.rect_filled(tip, CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 250, 228, 242));
                    painter.rect_stroke(
                        tip,
                        CornerRadius::same(8),
                        Stroke::new(1.2_f32, color.to_color32()),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        tip.left_top() + Vec2::new(8.0, 6.0),
                        Align2::LEFT_TOP,
                        preview,
                        FontId::proportional(11.5),
                        Color32::from_rgb(32, 30, 26),
                    );
                }
            }
            AnnotationKind::Callout {
                rect,
                anchor,
                text,
                color,
                font_size,
                bg_color,
            } => {
                // Leader arrow from box nearest edge to anchor tip (#16)
                let start = PdfPt::new(
                    anchor.x.clamp(rect.x, rect.x + rect.w),
                    anchor.y.clamp(rect.y, rect.y + rect.h),
                );
                let p0 = start.to_screen(origin, scale, page_w, page_h, rot);
                let p1 = anchor.to_screen(origin, scale, page_w, page_h, rot);
                let col = color.to_color32();
                let st = Stroke::new((1.6 * scale).max(1.2), col);
                painter.line_segment([p0, p1], st);
                let (lw, rw) = arrow_wings(start, *anchor, 10.0);
                painter.line_segment([p1, lw.to_screen(origin, scale, page_w, page_h, rot)], st);
                painter.line_segment([p1, rw.to_screen(origin, scale, page_w, page_h, rot)], st);
                if selected_id == Some(annot.id) {
                    painter.circle_filled(p1, 5.0, Color32::WHITE);
                    painter.circle_stroke(p1, 5.0, Stroke::new(1.8_f32, Color32::from_rgb(96, 205, 255)));
                }

                if editing_freetext_id == Some(annot.id) {
                    continue;
                }
                let sr = rect.to_screen(origin, scale, page_w, page_h, rot);
                let bg = bg_color
                    .map(|b| b.to_color32())
                    .unwrap_or(Color32::from_rgba_unmultiplied(255, 252, 236, 238));
                painter.rect_filled(sr, CornerRadius::same(7), bg);
                painter.rect_stroke(sr, CornerRadius::same(7), Stroke::new(1.2_f32, col), egui::StrokeKind::Inside);
                painter.text(
                    sr.left_top() + Vec2::new(6.0, 5.0),
                    Align2::LEFT_TOP,
                    text,
                    FontId::proportional((*font_size * scale).max(9.0)),
                    col,
                );
            }
            AnnotationKind::Redaction { rect, applied } => {
                let sr = rect.to_screen(origin, scale, page_w, page_h, rot);
                if *applied {
                    painter.rect_filled(sr, CornerRadius::ZERO, Color32::BLACK);
                } else {
                    painter.rect_filled(sr, CornerRadius::same(2), Color32::from_rgba_unmultiplied(20, 20, 22, 185));
                    let red = Stroke::new(1.6_f32, Color32::from_rgb(239, 68, 68));
                    draw_dashed_segment(painter, sr.left_top(), sr.right_top(), red, 6.0, 4.0);
                    draw_dashed_segment(painter, sr.right_top(), sr.right_bottom(), red, 6.0, 4.0);
                    draw_dashed_segment(painter, sr.right_bottom(), sr.left_bottom(), red, 6.0, 4.0);
                    draw_dashed_segment(painter, sr.left_bottom(), sr.left_top(), red, 6.0, 4.0);
                    if sr.width() > 48.0 && sr.height() > 14.0 {
                        painter.text(
                            sr.center(),
                            Align2::CENTER_CENTER,
                            "REDACT",
                            FontId::proportional(10.0),
                            Color32::from_rgb(255, 160, 160),
                        );
                    }
                }
            }
            AnnotationKind::ImageStamp { rect, png_bytes, .. } => {
                let tex = image_textures.entry(annot.id).or_insert_with(|| {
                    let ci = image::load_from_memory(png_bytes)
                        .map(|img| {
                            let rgba = img.to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            )
                        })
                        .unwrap_or_else(|_| egui::ColorImage::new([4, 4], Color32::GRAY));
                    ctx.load_texture(format!("stamp_{}", annot.id), ci, egui::TextureOptions::LINEAR)
                });
                let sr = rect.to_screen(origin, scale, page_w, page_h, rot);
                painter.image(
                    tex.id(),
                    sr,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            AnnotationKind::SavedNative { rect, .. } => {
                if active_tool == Tool::Eraser {
                    let sr = rect.to_screen(origin, scale, page_w, page_h, rot);
                    painter.rect_stroke(
                        sr,
                        CornerRadius::same(2),
                        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(239, 68, 68, 150)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        // Touch-aware selection frame & handles (ONLY for movable/resizable annotations — NEVER for text-locked Highlights/Underlines!)
        if selected_id == Some(annot.id) && !annot.is_text_locked() {
            let cyan = Color32::from_rgb(96, 205, 255);
            let handle_r = if prefs.touch_mode { 8.0_f32 } else { 5.5_f32 };
            let box_sz = if prefs.touch_mode { 14.0_f32 } else { 9.0_f32 };

            if let AnnotationKind::Shape {
                kind: ShapeKind::Arrow,
                start,
                end,
                ..
            } = &annot.kind
            {
                for p in [
                    start.to_screen(origin, scale, page_w, page_h, rot),
                    end.to_screen(origin, scale, page_w, page_h, rot),
                ] {
                    painter.circle_filled(p, handle_r, Color32::WHITE);
                    painter.circle_stroke(p, handle_r, Stroke::new(2.0_f32, cyan));
                }
            } else {
                let sr = annot.bounds().to_screen(origin, scale, page_w, page_h, rot).expand(3.0);
                painter.rect_stroke(sr, CornerRadius::same(3), Stroke::new(1.6_f32, cyan), egui::StrokeKind::Outside);
                for c in [sr.left_top(), sr.right_top(), sr.left_bottom(), sr.right_bottom()] {
                    painter.rect_filled(
                        Rect::from_center_size(c, Vec2::splat(box_sz)),
                        CornerRadius::same(3),
                        Color32::WHITE,
                    );
                    painter.rect_stroke(
                        Rect::from_center_size(c, Vec2::splat(box_sz)),
                        CornerRadius::same(3),
                        Stroke::new(1.8_f32, cyan),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }

    // 3. Live drag-in-progress preview
    let hl_preset = if active_tool == Tool::Highlight2 { prefs.hl2 } else { prefs.hl1 };
    let ul_preset = prefs.ul1;

    match active_drag {
        ActiveDrag::TextSelect {
            page,
            start,
            current,
        } if *page == page_idx => {
            if let Some(chars) = page_chars {
                let (_, quads) = extract_selected_text(chars, *start, *current);
                let sel_fill = Color32::from_rgba_unmultiplied(0, 120, 215, 86);
                for q in quads {
                    painter.rect_filled(
                        q.to_screen(origin, scale, page_w, page_h, rot),
                        CornerRadius::same(2),
                        sel_fill,
                    );
                }
            }
        }
        ActiveDrag::HighlightSnap {
            page,
            start,
            current,
            fallback_points,
        } if *page == page_idx => {
            let preview_col = Color32::from_rgba_unmultiplied(
                hl_preset.color.r,
                hl_preset.color.g,
                hl_preset.color.b,
                88,
            );
            let snapped = page_chars
                .map(|chars| compute_text_snap_quads(chars, *start, *current))
                .unwrap_or_default();
            if !snapped.is_empty() {
                for q in &snapped {
                    let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                    let rr = ((sr.height() * 0.34).clamp(3.0, 9.0)) as u8;
                    painter.rect_filled(sr, CornerRadius::same(rr), preview_col);
                }
            } else if fallback_points.len() >= 2 {
                let pts: Vec<Pos2> = fallback_points
                    .iter()
                    .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                    .collect();
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new((hl_preset.thickness * scale).max(8.0), preview_col),
                ));
            }
        }
        ActiveDrag::FreehandHighlight { page, points } if *page == page_idx && points.len() >= 2 => {
            let preview_col = Color32::from_rgba_unmultiplied(
                hl_preset.color.r,
                hl_preset.color.g,
                hl_preset.color.b,
                86,
            );
            let pts: Vec<Pos2> = points
                .iter()
                .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                .collect();
            painter.add(egui::Shape::line(
                pts,
                Stroke::new((hl_preset.thickness * scale).max(8.0), preview_col),
            ));
        }
        ActiveDrag::UnderlineSnap {
            page,
            start,
            current,
            fallback_points,
        } if *page == page_idx => {
            let sw = (ul_preset.thickness * scale).max(1.6);
            let col = ul_preset.color.to_color32();
            let snapped = page_chars
                .map(|chars| compute_text_snap_quads(chars, *start, *current))
                .unwrap_or_default();
            if !snapped.is_empty() {
                for q in &snapped {
                    let sr = q.to_screen(origin, scale, page_w, page_h, rot);
                    let y = (sr.bottom() - (sw * 0.45).min(2.0)).max(sr.top() + 2.0);
                    painter.line_segment([Pos2::new(sr.left() + 1.0, y), Pos2::new(sr.right() - 1.0, y)], Stroke::new(sw, col));
                }
            } else if fallback_points.len() >= 2 {
                let pts: Vec<Pos2> = fallback_points
                    .iter()
                    .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(sw, col)));
            }
        }
        ActiveDrag::FreehandUnderline { page, start, points } if *page == page_idx && points.len() >= 2 => {
            let sw = (ul_preset.thickness * scale).max(1.6);
            let col = ul_preset.color.to_color32();
            let shift = ctx.input(|i| i.modifiers.shift);
            if shift {
                let last = *points.last().unwrap();
                let a = start.to_screen(origin, scale, page_w, page_h, rot);
                let b = PdfPt::new(last.x, start.y).to_screen(origin, scale, page_w, page_h, rot);
                painter.line_segment([a, b], Stroke::new(sw, col));
            } else {
                let pts: Vec<Pos2> = points
                    .iter()
                    .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(sw, col)));
            }
        }
        ActiveDrag::Ink {
            page,
            points,
            pressures,
            used_pen_tool2,
            ..
        } if *page == page_idx && points.len() >= 2 => {
            let live_preset = if *used_pen_tool2 { prefs.pen2 } else { prefs.pen1 };
            paint_variable_width_ink(
                painter,
                origin,
                scale,
                page_w,
                page_h,
                rot,
                points,
                pressures,
                live_preset.color.to_color32(),
                live_preset.thickness,
                prefs.stylus.pressure_sensitivity,
            );
        }
        ActiveDrag::Shape {
            page,
            kind,
            start,
            current,
        } if *page == page_idx => {
            let shift = ctx.input(|i| i.modifiers.shift);
            let snapped = constrain_shape_end(*kind, *start, *current, shift);
            paint_shape_rich(
                painter,
                origin,
                scale,
                page_w,
                page_h,
                rot,
                *kind,
                *start,
                snapped,
                prefs.shape_color,
                prefs.shape_width,
                prefs.shape_fill,
                prefs.shape_dashed,
                prefs.shape_opacity,
            );
        }
        ActiveDrag::Redact {
            page,
            start,
            current,
        } if *page == page_idx => {
            let sr = PdfRect::from_points(*start, *current).to_screen(origin, scale, page_w, page_h, rot);
            painter.rect_filled(sr, CornerRadius::same(2), Color32::from_rgba_unmultiplied(20, 20, 22, 165));
            let red = Stroke::new(1.6_f32, Color32::from_rgb(239, 68, 68));
            draw_dashed_segment(painter, sr.left_top(), sr.right_top(), red, 6.0, 4.0);
            draw_dashed_segment(painter, sr.right_top(), sr.right_bottom(), red, 6.0, 4.0);
            draw_dashed_segment(painter, sr.right_bottom(), sr.left_bottom(), red, 6.0, 4.0);
            draw_dashed_segment(painter, sr.left_bottom(), sr.left_top(), red, 6.0, 4.0);
        }
        ActiveDrag::Callout {
            page,
            anchor,
            current,
        } if *page == page_idx => {
            let p0 = anchor.to_screen(origin, scale, page_w, page_h, rot);
            let p1 = current.to_screen(origin, scale, page_w, page_h, rot);
            let col = prefs.shape_color.to_color32();
            painter.line_segment([p1, p0], Stroke::new(1.6_f32, col));
            let box_r = Rect::from_min_size(p1, Vec2::new(170.0 * scale, 48.0 * scale));
            painter.rect_filled(box_r, CornerRadius::same(7), Color32::from_rgba_unmultiplied(255, 252, 236, 220));
            painter.rect_stroke(box_r, CornerRadius::same(7), Stroke::new(1.2_f32, col), egui::StrokeKind::Inside);
        }
        _ => {}
    }

    // 4. Clickable PDF Link Hover Hint (#7), I-Beam text cursor & XP-Pen Hover Nib Ring
    if let Some(hover_pos) = ctx.input(|i| i.pointer.hover_pos()) {
        let page_screen_rect =
            PdfRect::new(0.0, 0.0, page_w, page_h).to_screen(origin, scale, page_w, page_h, rot);
        if page_screen_rect.contains(hover_pos) {
            let pen = pen_snapshot();
            let pt = PdfPt::from_screen(hover_pos, origin, scale, page_w, page_h, rot);

            // Check clickable PDF links first in Select mode
            let mut over_link = false;
            if active_tool == Tool::Select && !pen.is_pen_active() {
                if let Some(link) = page_links.iter().find(|l| l.rect.contains(pt, 2.0)) {
                    over_link = true;
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    let sr = link.rect.to_screen(origin, scale, page_w, page_h, rot);
                    painter.rect_filled(
                        sr,
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(0, 120, 212, 34),
                    );
                    painter.line_segment(
                        [Pos2::new(sr.left(), sr.bottom()), Pos2::new(sr.right(), sr.bottom())],
                        Stroke::new(1.2_f32, Color32::from_rgb(0, 120, 212)),
                    );
                    let label = match &link.dest {
                        LinkDest::InternalPage(p_idx) => format!("Jump to page {}", p_idx + 1),
                        LinkDest::ExternalUrl(u) => {
                            if u.len() > 48 {
                                format!("{}...", &u[..45])
                            } else {
                                u.clone()
                            }
                        }
                    };
                    let tip_r = Rect::from_min_size(
                        Pos2::new(sr.left(), (sr.top() - 24.0).max(52.0)),
                        Vec2::new((label.len() as f32 * 6.5 + 16.0).clamp(90.0, 320.0), 21.0),
                    );
                    painter.rect_filled(tip_r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(24, 26, 30, 232));
                    painter.text(
                        tip_r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
            }

            if !over_link
                && (active_tool == Tool::Select
                    || (matches!(active_tool, Tool::Highlight1 | Tool::Highlight2)
                        && hl_preset.mode == HighlighterMode::TextSnap)
                    || (active_tool == Tool::Underline1 && ul_preset.mode == HighlighterMode::TextSnap))
                && !pen.is_pen_active()
            {
                if let Some(chars) = page_chars {
                    if !compute_text_snap_quads(chars, pt, pt).is_empty() {
                        ctx.set_cursor_icon(egui::CursorIcon::Text);
                    }
                }
            }

            if prefs.stylus.hover_cursor {
                let stylus_erasing = pen.wants_stylus_eraser(prefs.stylus.barrel_button_erases);
                let show_nib = stylus_erasing
                    || pen.is_pen_active()
                    || matches!(
                        active_tool,
                        Tool::Pen1
                            | Tool::Pen2
                            | Tool::Eraser
                            | Tool::Highlight1
                            | Tool::Highlight2
                            | Tool::Underline1
                            | Tool::Redact
                    );
                if show_nib {
                    if active_tool == Tool::Redact {
                        painter.rect_stroke(
                            Rect::from_center_size(hover_pos, Vec2::new(16.0, 12.0)),
                            CornerRadius::same(2),
                            Stroke::new(1.5_f32, Color32::from_rgb(239, 68, 68)),
                            egui::StrokeKind::Outside,
                        );
                    } else if stylus_erasing || active_tool == Tool::Eraser {
                        let r = (10.0 * scale).clamp(7.0, 18.0);
                        painter.circle_stroke(
                            hover_pos,
                            r,
                            Stroke::new(1.5_f32, Color32::from_rgb(220, 38, 38)),
                        );
                        painter.circle_filled(hover_pos, 1.8, Color32::from_rgb(220, 38, 38));
                    } else if matches!(active_tool, Tool::Highlight1 | Tool::Highlight2) {
                        let r = (hl_preset.thickness * 0.45 * scale).clamp(5.0, 20.0);
                        let c = hl_preset.color.opaque();
                        painter.circle_filled(
                            hover_pos,
                            r,
                            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 70),
                        );
                        painter.circle_stroke(hover_pos, r, Stroke::new(1.2_f32, c));
                    } else if active_tool == Tool::Underline1 {
                        let c = ul_preset.color.opaque();
                        painter.line_segment(
                            [hover_pos + Vec2::new(-8.0, 6.0), hover_pos + Vec2::new(8.0, 6.0)],
                            Stroke::new(2.2_f32, c),
                        );
                    } else {
                        let active_pen = if active_tool == Tool::Pen2 { prefs.pen2 } else { prefs.pen1 };
                        let p_mul = if prefs.stylus.pressure_sensitivity && pen.is_pen_active() {
                            0.42 + 0.92 * apply_pressure_curve(pen.pressure, prefs.stylus.pressure_curve)
                        } else {
                            1.0
                        };
                        let r = (active_pen.thickness * 0.55 * p_mul * scale).clamp(2.5, 16.0);
                        let col = active_pen.color.opaque();
                        painter.circle_stroke(hover_pos, r + 1.5, Stroke::new(1.2_f32, col));
                        painter.circle_filled(hover_pos, (r * 0.45).max(1.5), col);
                    }
                }
            }
        }
    }
}

/// Renders smooth variable-width XP-Pen pressure-sensitive ink strokes with round joins & tapered tips!
#[allow(clippy::too_many_arguments)]
fn paint_variable_width_ink(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    points: &[PdfPt],
    pressures: &[f32],
    color: Color32,
    base_width: f32,
    pressure_enabled: bool,
) {
    if points.len() < 2 {
        return;
    }
    if !pressure_enabled || pressures.len() != points.len() {
        let screen_pts: Vec<Pos2> = points
            .iter()
            .map(|p| p.to_screen(origin, scale, page_w, page_h, rot))
            .collect();
        painter.add(egui::Shape::line(
            screen_pts,
            Stroke::new((base_width * scale).max(1.2), color),
        ));
        return;
    }

    let mut prev_pos = points[0].to_screen(origin, scale, page_w, page_h, rot);
    let mut prev_p = pressures[0].clamp(0.05, 1.0);
    let first_r = (base_width * (0.38 + 0.96 * prev_p) * scale * 0.5).max(0.6);
    painter.circle_filled(prev_pos, first_r, color);

    for i in 1..points.len() {
        let cur_pos = points[i].to_screen(origin, scale, page_w, page_h, rot);
        let cur_p = pressures[i].clamp(0.05, 1.0);
        let p_mid = (prev_p + cur_p) * 0.5;
        let seg_w = (base_width * (0.38 + 0.96 * p_mid) * scale).max(1.0);
        painter.line_segment([prev_pos, cur_pos], Stroke::new(seg_w, color));
        painter.circle_filled(cur_pos, seg_w * 0.5, color);
        prev_pos = cur_pos;
        prev_p = cur_p;
    }
}

fn draw_dashed_segment(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let diff = b - a;
    let total = diff.length();
    if total < 1.0 {
        return;
    }
    let dir = diff / total;
    let mut d = 0.0;
    while d < total {
        let seg_end = (d + dash).min(total);
        painter.line_segment([a + dir * d, a + dir * seg_end], stroke);
        d += dash + gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_shape_rich(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    kind: ShapeKind,
    start: PdfPt,
    end: PdfPt,
    stroke_rgba: Rgba,
    width: f32,
    fill_rgba: Option<Rgba>,
    dashed: bool,
    opacity: f32,
) {
    let op = opacity.clamp(0.15, 1.0);
    let color = Color32::from_rgba_unmultiplied(
        stroke_rgba.r,
        stroke_rgba.g,
        stroke_rgba.b,
        ((stroke_rgba.a as f32) * op).round() as u8,
    );
    let fill_col = fill_rgba.map(|fc| {
        Color32::from_rgba_unmultiplied(fc.r, fc.g, fc.b, ((fc.a as f32) * op).round() as u8)
    });
    let stroke = Stroke::new((width * scale).max(1.5), color);
    let dash = (7.0 * scale).clamp(4.0, 14.0);
    let gap = (4.5 * scale).clamp(3.0, 10.0);

    match kind {
        ShapeKind::Rectangle => {
            let r = PdfRect::from_points(start, end).to_screen(origin, scale, page_w, page_h, rot);
            if let Some(fc) = fill_col {
                painter.rect_filled(r, CornerRadius::same(2), fc);
            }
            if dashed {
                draw_dashed_segment(painter, r.left_top(), r.right_top(), stroke, dash, gap);
                draw_dashed_segment(painter, r.right_top(), r.right_bottom(), stroke, dash, gap);
                draw_dashed_segment(painter, r.right_bottom(), r.left_bottom(), stroke, dash, gap);
                draw_dashed_segment(painter, r.left_bottom(), r.left_top(), stroke, dash, gap);
            } else {
                painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            }
        }
        ShapeKind::Ellipse => {
            let r = PdfRect::from_points(start, end).to_screen(origin, scale, page_w, page_h, rot);
            let center = r.center();
            let rx = r.width() * 0.5;
            let ry = r.height() * 0.5;
            let steps = 56;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
                    Pos2::new(center.x + rx * a.cos(), center.y + ry * a.sin())
                })
                .collect();
            if let Some(fc) = fill_col {
                painter.add(egui::Shape::convex_polygon(pts[..steps].to_vec(), fc, Stroke::NONE));
            }
            if dashed {
                for i in (0..steps).step_by(2) {
                    painter.line_segment([pts[i], pts[i + 1]], stroke);
                }
            } else {
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        ShapeKind::Arrow => {
            let p0 = start.to_screen(origin, scale, page_w, page_h, rot);
            let p1 = end.to_screen(origin, scale, page_w, page_h, rot);
            if dashed {
                draw_dashed_segment(painter, p0, p1, stroke, dash, gap);
            } else {
                painter.line_segment([p0, p1], stroke);
            }
            let (lw, rw) = arrow_wings(start, end, 14.0);
            painter.line_segment([p1, lw.to_screen(origin, scale, page_w, page_h, rot)], stroke);
            painter.line_segment([p1, rw.to_screen(origin, scale, page_w, page_h, rot)], stroke);
        }
    }
}

/// Handles mouse, pen/stylus, clickable links, locked text-snap highlights/underlines & touch gestures!
#[allow(clippy::too_many_arguments)]
pub fn handle_page_pointer(
    ctx: &egui::Context,
    resp: &egui::Response,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    page_idx: usize,
    active_tool: Tool,
    prefs: &AppPrefs,
    annotations: &[Annotation],
    page_chars: Option<&[CharBox]>,
    page_links: &[PageLink],
    selected_id: Option<u64>,
    active_drag: &mut ActiveDrag,
    long_press: &mut LongPressTracker,
    ctx_menu: &mut ContextMenuState,
    radial_wheel: &mut RadialWheelState,
    next_annot_id: &mut u64,
    events: &mut Vec<ReaderEvent>,
) {
    if ctx.input(|i| i.multi_touch().is_some()) {
        *active_drag = ActiveDrag::None;
        long_press.started_at = None;
        return;
    }

    let pen = pen_snapshot();
    if prefs.stylus.palm_rejection && pen.is_palm_touch() {
        return;
    }

    let pointer_pos = resp.interact_pointer_pos();
    let hit_radius = (if prefs.touch_mode { 22.0 } else { 13.0 }) / scale.max(0.25);

    // XP-Pen barrel button -> Radial Quick-Wheel (#4) when configured!
    if prefs.stylus.barrel_opens_radial && pen.is_pen_active() && resp.secondary_clicked() {
        if let Some(pos) = pointer_pos {
            radial_wheel.open = !radial_wheel.open;
            radial_wheel.center = pos;
            ctx_menu.open = false;
            return;
        }
    }

    // XP-Pen Mouse-Mode Barrel Eraser Fallback
    if prefs.stylus.barrel_button_erases
        && !prefs.stylus.barrel_opens_radial
        && matches!(active_tool, Tool::Pen1 | Tool::Pen2)
        && resp.dragged_by(egui::PointerButton::Secondary)
    {
        if let Some(sp) = pointer_pos {
            let pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
            events.push(ReaderEvent::EraseAt(page_idx, pt));
            ctx_menu.open = false;
            return;
        }
    }

    // Right-click opens context-aware Windows 11 Fluent Context Menu
    if resp.secondary_clicked() && !pen.wants_stylus_eraser(prefs.stylus.barrel_button_erases) {
        if let Some(pos) = pointer_pos {
            let pt = PdfPt::from_screen(pos, origin, scale, page_w, page_h, rot);
            let hit = annotations
                .iter()
                .rev()
                .find(|a| a.page_index == page_idx && !a.is_deleted && a.hit_test(pt, hit_radius));
            ctx_menu.open = true;
            ctx_menu.screen_pos = pos;
            ctx_menu.pdf_page = page_idx;
            ctx_menu.pdf_pt = pt;
            ctx_menu.hit_annot_id = hit.map(|a| a.id);
            ctx_menu.hit_is_freetext = hit.is_some_and(|a| matches!(a.kind, AnnotationKind::FreeText { .. }));
            ctx_menu.hit_can_recolor = hit.is_some_and(|a| a.color().is_some());
            ctx_menu.hit_is_highlight = hit.is_some_and(|a| {
                matches!(
                    a.kind,
                    AnnotationKind::Highlight { .. } | AnnotationKind::FreehandHighlight { .. }
                )
            });
            radial_wheel.open = false;
        }
        return;
    }

    // Long-press touch gesture opens Context Menu on touchscreens
    if active_tool == Tool::Select && resp.is_pointer_button_down_on() && !pen.is_pen_active() {
        if let Some(sp) = pointer_pos {
            match long_press.started_at {
                None => {
                    long_press.started_at = Some(Instant::now());
                    long_press.start_pos = sp;
                    long_press.page = page_idx;
                    long_press.pdf_pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
                    long_press.triggered = false;
                }
                Some(t0) => {
                    if sp.distance(long_press.start_pos) > 10.0 {
                        long_press.started_at = None;
                    } else if !long_press.triggered && t0.elapsed().as_millis() >= 480 {
                        long_press.triggered = true;
                        *active_drag = ActiveDrag::None;
                        ctx_menu.open = true;
                        ctx_menu.screen_pos = sp;
                        ctx_menu.pdf_page = long_press.page;
                        ctx_menu.pdf_pt = long_press.pdf_pt;
                        return;
                    }
                }
            }
            ctx.request_repaint();
        }
    } else if !resp.is_pointer_button_down_on() && long_press.page == page_idx {
        long_press.started_at = None;
    }

    // Double-click any FreeText or Callout in Select mode to re-edit immediately
    if resp.double_clicked_by(egui::PointerButton::Primary) && active_tool == Tool::Select {
        if let Some(sp) = pointer_pos {
            let pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
            if let Some(a) = annotations.iter().rev().find(|a| {
                a.page_index == page_idx
                    && !a.is_deleted
                    && matches!(a.kind, AnnotationKind::FreeText { .. } | AnnotationKind::Callout { .. })
                    && a.hit_test(pt, hit_radius)
            }) {
                events.push(ReaderEvent::EditExistingFreeText(a.id));
                return;
            }
        }
    }

    // Primary drag start
    if resp.drag_started_by(egui::PointerButton::Primary) {
        if let Some(sp) = pointer_pos {
            let pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
            ctx_menu.open = false;
            radial_wheel.open = false;

            if pen.wants_stylus_eraser(prefs.stylus.barrel_button_erases && !prefs.stylus.barrel_opens_radial) {
                *active_drag = ActiveDrag::StylusErase;
                events.push(ReaderEvent::EraseAt(page_idx, pt));
                return;
            }

            let initial_pressure = if pen.is_pen_active() {
                apply_pressure_curve(pen.pressure, prefs.stylus.pressure_curve)
            } else {
                0.65
            };

            match active_tool {
                Tool::Select => {
                    // 1. Check handles of currently selected MOVABLE annotation (NEVER text-locked highlights/underlines!)
                    if let Some(sid) = selected_id {
                        if let Some(a) = annotations.iter().find(|a| {
                            a.id == sid && a.page_index == page_idx && !a.is_text_locked()
                        }) {
                            let h = a.hit_handle(pt, hit_radius);
                            if h != DragHandle::None {
                                *active_drag = ActiveDrag::MoveOrResize {
                                    annot_id: sid,
                                    handle: h,
                                    last_pt: pt,
                                    recorded_undo: false,
                                };
                                return;
                            }
                        }
                    }
                    // 2. XP-Pen Auto-Ink
                    if prefs.stylus.stylus_auto_ink && pen.is_pen_active() {
                        *active_drag = ActiveDrag::Ink {
                            page: page_idx,
                            points: vec![pt],
                            pressures: vec![initial_pressure],
                            last_time: Instant::now(),
                            used_pen_tool2: false,
                        };
                        return;
                    }
                    // 3. Hit-test topmost MOVABLE annotation (Text-Snap Highlights & Underlines are LOCKED to text!)
                    let hit = annotations.iter().rev().find(|a| {
                        a.page_index == page_idx && !a.is_text_locked() && a.hit_test(pt, hit_radius * 0.7)
                    });
                    if let Some(a) = hit {
                        let id = a.id;
                        events.push(ReaderEvent::SetTextSelection(None));
                        events.push(ReaderEvent::SelectAnnotation(Some(id)));
                        *active_drag = ActiveDrag::MoveOrResize {
                            annot_id: id,
                            handle: DragHandle::Move,
                            last_pt: pt,
                            recorded_undo: false,
                        };
                    } else if pen.device != InputDevice::Touch
                        && page_chars.map_or(false, |chars| !compute_text_snap_quads(chars, pt, pt).is_empty())
                    {
                        // 4. Drag over PDF/OCR text (even if highlighted/underlined!) -> clean Text Selection!
                        events.push(ReaderEvent::SelectAnnotation(None));
                        events.push(ReaderEvent::SetTextSelection(None));
                        *active_drag = ActiveDrag::TextSelect {
                            page: page_idx,
                            start: pt,
                            current: pt,
                        };
                    } else {
                        // 5. Finger Touch drag or blank-area drag -> smooth Touch Pan
                        events.push(ReaderEvent::SelectAnnotation(None));
                        events.push(ReaderEvent::SetTextSelection(None));
                        *active_drag = ActiveDrag::TouchPan { last_screen: sp };
                    }
                }
                Tool::Highlight1 | Tool::Highlight2 => {
                    let preset = if active_tool == Tool::Highlight2 { prefs.hl2 } else { prefs.hl1 };
                    match preset.mode {
                        HighlighterMode::TextSnap => {
                            *active_drag = ActiveDrag::HighlightSnap {
                                page: page_idx,
                                start: pt,
                                current: pt,
                                fallback_points: vec![pt],
                            };
                        }
                        HighlighterMode::Freehand => {
                            *active_drag = ActiveDrag::FreehandHighlight {
                                page: page_idx,
                                points: vec![pt],
                            };
                        }
                    }
                }
                Tool::Underline1 => match prefs.ul1.mode {
                    HighlighterMode::TextSnap => {
                        *active_drag = ActiveDrag::UnderlineSnap {
                            page: page_idx,
                            start: pt,
                            current: pt,
                            fallback_points: vec![pt],
                        };
                    }
                    HighlighterMode::Freehand => {
                        *active_drag = ActiveDrag::FreehandUnderline {
                            page: page_idx,
                            start: pt,
                            points: vec![pt],
                        };
                    }
                },
                Tool::Pen1 | Tool::Pen2 => {
                    *active_drag = ActiveDrag::Ink {
                        page: page_idx,
                        points: vec![pt],
                        pressures: vec![initial_pressure],
                        last_time: Instant::now(),
                        used_pen_tool2: active_tool == Tool::Pen2,
                    };
                }
                Tool::Eraser => {
                    events.push(ReaderEvent::EraseAt(page_idx, pt));
                }
                Tool::Rectangle => {
                    *active_drag = ActiveDrag::Shape {
                        page: page_idx,
                        kind: ShapeKind::Rectangle,
                        start: pt,
                        current: pt,
                    };
                }
                Tool::Ellipse => {
                    *active_drag = ActiveDrag::Shape {
                        page: page_idx,
                        kind: ShapeKind::Ellipse,
                        start: pt,
                        current: pt,
                    };
                }
                Tool::Arrow => {
                    *active_drag = ActiveDrag::Shape {
                        page: page_idx,
                        kind: ShapeKind::Arrow,
                        start: pt,
                        current: pt,
                    };
                }
                Tool::WriteText => {
                    events.push(ReaderEvent::StartWriteText(page_idx, pt));
                }
                Tool::StickyNote => {
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page_idx,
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
                        },
                        "Add Sticky Note".into(),
                    ));
                }
                Tool::Callout => {
                    *active_drag = ActiveDrag::Callout {
                        page: page_idx,
                        anchor: pt,
                        current: pt,
                    };
                }
                Tool::Redact => {
                    *active_drag = ActiveDrag::Redact {
                        page: page_idx,
                        start: pt,
                        current: pt,
                    };
                }
            }
        }
    }

    // Single tap / click (including Clickable PDF Links #7!)
    if resp.clicked_by(egui::PointerButton::Primary) && !long_press.triggered {
        if let Some(sp) = pointer_pos {
            let pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
            ctx_menu.open = false;
            radial_wheel.open = false;
            match active_tool {
                Tool::Select => {
                    // Check clickable PDF links first!
                    if let Some(link) = page_links.iter().find(|l| l.rect.contains(pt, 2.0)) {
                        events.push(ReaderEvent::ClickLink(link.dest.clone()));
                        return;
                    }
                    events.push(ReaderEvent::SetTextSelection(None));
                    let hit = annotations
                        .iter()
                        .rev()
                        .find(|a| a.page_index == page_idx && a.hit_test(pt, hit_radius * 0.75));
                    if let Some(a) = hit {
                        if matches!(a.kind, AnnotationKind::StickyNote { .. }) {
                            events.push(ReaderEvent::ToggleStickyNote(a.id));
                        }
                    }
                    events.push(ReaderEvent::SelectAnnotation(hit.map(|a| a.id)));
                }
                Tool::Eraser => {
                    events.push(ReaderEvent::EraseAt(page_idx, pt));
                }
                Tool::WriteText => {
                    events.push(ReaderEvent::StartWriteText(page_idx, pt));
                }
                Tool::StickyNote => {
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page_idx,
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
                        },
                        "Add Sticky Note".into(),
                    ));
                }
                _ => {}
            }
        }
    }

    // Drag motion
    if resp.dragged_by(egui::PointerButton::Primary) {
        if let Some(sp) = pointer_pos {
            let pt = PdfPt::from_screen(sp, origin, scale, page_w, page_h, rot);
            if active_tool == Tool::Eraser
                || matches!(active_drag, ActiveDrag::StylusErase)
                || pen.wants_stylus_eraser(prefs.stylus.barrel_button_erases && !prefs.stylus.barrel_opens_radial)
            {
                events.push(ReaderEvent::EraseAt(page_idx, pt));
                return;
            }
            match active_drag {
                ActiveDrag::TouchPan { last_screen } => {
                    let delta = sp - *last_screen;
                    if delta.length_sq() > 0.25 {
                        events.push(ReaderEvent::PanScroll(delta));
                        *last_screen = sp;
                    }
                }
                ActiveDrag::TextSelect { current, .. } => {
                    *current = pt;
                }
                ActiveDrag::HighlightSnap {
                    current,
                    fallback_points,
                    ..
                }
                | ActiveDrag::UnderlineSnap {
                    current,
                    fallback_points,
                    ..
                } => {
                    *current = pt;
                    if let Some(last) = fallback_points.last() {
                        if (pt.x - last.x).hypot(pt.y - last.y) >= 2.0 {
                            fallback_points.push(pt);
                        }
                    }
                }
                ActiveDrag::FreehandHighlight { points, .. }
                | ActiveDrag::FreehandUnderline { points, .. } => {
                    if let Some(last) = points.last() {
                        if (pt.x - last.x).hypot(pt.y - last.y) >= 1.5 {
                            points.push(pt);
                        }
                    }
                }
                ActiveDrag::Ink {
                    points,
                    pressures,
                    last_time,
                    ..
                } => {
                    if let Some(last) = points.last() {
                        let dist = (pt.x - last.x).hypot(pt.y - last.y);
                        if dist >= 1.1 {
                            let now = Instant::now();
                            let dt_s = now.duration_since(*last_time).as_secs_f32().max(0.004);
                            let raw_p = if pen.is_pen_active() {
                                let tilt_boost =
                                    ((pen.tilt_x.abs().max(pen.tilt_y.abs()) as f32) / 90.0) * 0.12;
                                apply_pressure_curve(pen.pressure + tilt_boost, prefs.stylus.pressure_curve)
                            } else {
                                let speed = dist / dt_s;
                                (0.92 - (speed / 900.0).min(0.42)).clamp(0.45, 0.95)
                            };
                            let prev_p = pressures.last().copied().unwrap_or(raw_p);
                            let smooth_p = prev_p * 0.35 + raw_p * 0.65;
                            points.push(pt);
                            pressures.push(smooth_p);
                            *last_time = now;
                        }
                    }
                }
                ActiveDrag::Shape { current, .. }
                | ActiveDrag::Redact { current, .. }
                | ActiveDrag::Callout { current, .. } => *current = pt,
                ActiveDrag::MoveOrResize {
                    annot_id,
                    handle,
                    last_pt,
                    recorded_undo,
                } => {
                    let dx = pt.x - last_pt.x;
                    let dy = pt.y - last_pt.y;
                    if dx.abs() > 0.1 || dy.abs() > 0.1 {
                        if !*recorded_undo {
                            events.push(ReaderEvent::RecordUndo("Move / Resize".into()));
                            *recorded_undo = true;
                        }
                        events.push(ReaderEvent::MoveOrResizeAnnot {
                            id: *annot_id,
                            handle: *handle,
                            dx,
                            dy,
                        });
                        *last_pt = pt;
                    }
                }
                ActiveDrag::StylusErase | ActiveDrag::None => {}
            }
        }
    }

    // Drag release -> finalize annotation!
    if resp.drag_stopped_by(egui::PointerButton::Primary) {
        let finished = std::mem::replace(active_drag, ActiveDrag::None);
        let hl_preset = if active_tool == Tool::Highlight2 { prefs.hl2 } else { prefs.hl1 };
        let ul_preset = prefs.ul1;

        match finished {
            ActiveDrag::TextSelect {
                page,
                start,
                current,
            } => {
                if let Some(chars) = page_chars {
                    let (text, quads) = extract_selected_text(chars, start, current);
                    if !text.is_empty() && !quads.is_empty() {
                        events.push(ReaderEvent::SetTextSelection(Some(TextSelection {
                            page,
                            text,
                            quads,
                        })));
                    }
                }
            }
            ActiveDrag::HighlightSnap {
                page,
                start,
                current,
                fallback_points,
            } => {
                let (quoted_text, snapped) = page_chars
                    .map(|chars| extract_selected_text(chars, start, current))
                    .unwrap_or_default();
                let id = *next_annot_id;
                *next_annot_id += 1;

                if !snapped.is_empty() {
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::Highlight {
                                quads: snapped,
                                color: hl_preset.color,
                                quoted_text,
                            },
                        },
                        "Highlight Text".into(),
                    ));
                } else if fallback_points.len() >= 2 && (current.x - start.x).hypot(current.y - start.y) >= 6.0 {
                    let (smooth_pts, _) = smooth_ink_stroke(&fallback_points, &[]);
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::FreehandHighlight {
                                points: smooth_pts,
                                color: hl_preset.color,
                                width: hl_preset.thickness,
                            },
                        },
                        "Freehand Highlight".into(),
                    ));
                }
            }
            ActiveDrag::FreehandHighlight { page, points } => {
                if points.len() >= 2 {
                    let (smooth_pts, _) = smooth_ink_stroke(&points, &[]);
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::FreehandHighlight {
                                points: smooth_pts,
                                color: hl_preset.color,
                                width: hl_preset.thickness,
                            },
                        },
                        "Freehand Highlight".into(),
                    ));
                }
            }
            ActiveDrag::UnderlineSnap {
                page,
                start,
                current,
                fallback_points,
            } => {
                let (quoted_text, snapped) = page_chars
                    .map(|chars| extract_selected_text(chars, start, current))
                    .unwrap_or_default();
                let id = *next_annot_id;
                *next_annot_id += 1;

                if !snapped.is_empty() {
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::Underline {
                                quads: snapped,
                                color: ul_preset.color,
                                thickness: ul_preset.thickness,
                                quoted_text,
                            },
                        },
                        "Underline Text".into(),
                    ));
                } else if fallback_points.len() >= 2 && (current.x - start.x).hypot(current.y - start.y) >= 6.0 {
                    let shift = ctx.input(|i| i.modifiers.shift);
                    let final_pts = if shift {
                        vec![start, PdfPt::new(current.x, start.y)]
                    } else {
                        smooth_ink_stroke(&fallback_points, &[]).0
                    };
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::FreehandUnderline {
                                points: final_pts,
                                color: ul_preset.color,
                                thickness: ul_preset.thickness,
                            },
                        },
                        "Freehand Underline".into(),
                    ));
                }
            }
            ActiveDrag::FreehandUnderline { page, start, points } => {
                if points.len() >= 2 {
                    let shift = ctx.input(|i| i.modifiers.shift);
                    let final_pts = if shift {
                        let last = *points.last().unwrap();
                        vec![start, PdfPt::new(last.x, start.y)]
                    } else {
                        smooth_ink_stroke_weighted(&points, &[], prefs.stylus.stabilizer_strength).0
                    };
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::FreehandUnderline {
                                points: final_pts,
                                color: ul_preset.color,
                                thickness: ul_preset.thickness,
                            },
                        },
                        "Freehand Underline".into(),
                    ));
                }
            }
            ActiveDrag::Ink {
                page,
                points,
                pressures,
                used_pen_tool2,
                ..
            } => {
                if points.len() >= 2 {
                    let preset = if used_pen_tool2 { prefs.pen2 } else { prefs.pen1 };
                    let (final_pts, final_ps) = if prefs.stylus.stroke_smoothing {
                        smooth_ink_stroke_weighted(&points, &pressures, prefs.stylus.stabilizer_strength)
                    } else {
                        (points, pressures)
                    };
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::Ink {
                                points: final_pts,
                                pressures: final_ps,
                                color: preset.color,
                                width: preset.thickness,
                            },
                        },
                        "Pen Stroke".into(),
                    ));
                }
            }
            ActiveDrag::Shape {
                page,
                kind,
                start,
                current,
            } => {
                let shift = ctx.input(|i| i.modifiers.shift);
                let end = constrain_shape_end(kind, start, current, shift);
                if (end.x - start.x).hypot(end.y - start.y) >= 6.0 {
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::Shape {
                                kind,
                                start,
                                end,
                                stroke: prefs.shape_color,
                                width: prefs.shape_width,
                                fill: prefs.shape_fill,
                                dashed: prefs.shape_dashed,
                                opacity: prefs.shape_opacity,
                            },
                        },
                        format!("Draw {kind:?}"),
                    ));
                    events.push(ReaderEvent::SelectAnnotation(Some(id)));
                }
            }
            ActiveDrag::Redact { page, start, current } => {
                let rect = PdfRect::from_points(start, current);
                if rect.w >= 6.0 && rect.h >= 6.0 {
                    let id = *next_annot_id;
                    *next_annot_id += 1;
                    events.push(ReaderEvent::AddAnnotation(
                        Annotation {
                            id,
                            page_index: page,
                            native_annot_index: None,
                            is_new: true,
                            is_modified: false,
                            is_deleted: false,
                            kind: AnnotationKind::Redaction { rect, applied: false },
                        },
                        "Mark Redaction".into(),
                    ));
                    events.push(ReaderEvent::SelectAnnotation(Some(id)));
                }
            }
            ActiveDrag::Callout { page, anchor, current } => {
                let box_pos = if (current.x - anchor.x).hypot(current.y - anchor.y) < 14.0 {
                    PdfPt::new(anchor.x + 36.0, (anchor.y - 44.0).max(16.0))
                } else {
                    current
                };
                let id = *next_annot_id;
                *next_annot_id += 1;
                events.push(ReaderEvent::AddAnnotation(
                    Annotation {
                        id,
                        page_index: page,
                        native_annot_index: None,
                        is_new: true,
                        is_modified: false,
                        is_deleted: false,
                        kind: AnnotationKind::Callout {
                            rect: PdfRect::new(box_pos.x, box_pos.y, 180.0, 48.0),
                            anchor,
                            text: String::new(),
                            color: prefs.shape_color,
                            font_size: 13.5,
                            bg_color: Some(Rgba::new(255, 252, 236, 240)),
                        },
                    },
                    "Add Callout".into(),
                ));
                events.push(ReaderEvent::EditExistingFreeText(id));
            }
            ActiveDrag::MoveOrResize { .. }
            | ActiveDrag::TouchPan { .. }
            | ActiveDrag::StylusErase
            | ActiveDrag::None => {}
        }
    }
}

/// Rich inline Write-on-PDF overlay + floating Windows 11 mini formatting pill
/// (Font family, Bold, Italic, Background card fill, Size & full Color palette #16!).
#[allow(clippy::too_many_arguments)]
pub fn draw_inline_freetext_editor(
    ctx: &egui::Context,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    annot: &mut Annotation,
    just_created: &mut bool,
    dirty: &mut bool,
    p: &FluentPalette,
    touch_mode: bool,
    events: &mut Vec<ReaderEvent>,
) {
    let annot_id = annot.id;
    // Also support inline editing of Callout text boxes (#16)!
    if let AnnotationKind::Callout {
        rect,
        text,
        color,
        font_size,
        bg_color,
        ..
    } = &mut annot.kind
    {
        let screen_rect = rect.to_screen(origin, scale, page_w, page_h, rot);
        Area::new(Id::new(("win11_callout_edit", annot_id)))
            .fixed_pos(screen_rect.left_top())
            .order(Order::Foreground)
            .show(ctx, |ui| {
                let bg = bg_color
                    .map(|b| b.to_color32())
                    .unwrap_or(Color32::from_rgba_unmultiplied(255, 252, 236, 244));
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.4_f32, p.accent))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        let resp = ui.add(
                            egui::TextEdit::multiline(text)
                                .font(FontId::proportional((*font_size * scale).max(11.0)))
                                .text_color(color.to_color32())
                                .frame(false)
                                .hint_text("Type callout note...")
                                .desired_width(screen_rect.width().max(170.0))
                                .desired_rows(2),
                        );
                        if *just_created {
                            resp.request_focus();
                            *just_created = false;
                        }
                        if resp.changed() {
                            *dirty = true;
                            rect.h = (resp.rect.height() / scale.max(0.25) + 14.0).max(38.0);
                        }
                        ui.horizontal(|ui| {
                            if ui.small_button("Done").clicked() {
                                events.push(ReaderEvent::CommitWriteText);
                            }
                            if ui.small_button("Delete").clicked() {
                                events.push(ReaderEvent::DeleteAnnotation(annot_id));
                            }
                        });
                    });
            });
        return;
    }

    let AnnotationKind::FreeText {
        rect,
        text,
        color,
        font_size,
        bold,
        italic,
        font_family,
        bg_color,
    } = &mut annot.kind
    else {
        return;
    };

    let screen_rect = rect.to_screen(origin, scale, page_w, page_h, rot);

    let pill_pos = Pos2::new(
        screen_rect.left().clamp(12.0, (ctx.screen_rect().right() - 480.0).max(12.0)),
        (screen_rect.top() - 46.0).max(54.0),
    );
    Area::new(Id::new(("win11_write_pill", annot_id)))
        .fixed_pos(pill_pos)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, 10, 8, 5).show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Font Family cycle
                    if ui
                        .small_button(font_family.label())
                        .on_hover_text("Cycle font (Segoe UI / Serif / Mono)")
                        .clicked()
                    {
                        *font_family = match *font_family {
                            TextFontFamily::Sans => TextFontFamily::Serif,
                            TextFontFamily::Serif => TextFontFamily::Mono,
                            TextFontFamily::Mono => TextFontFamily::Sans,
                        };
                        *dirty = true;
                    }
                    if ui.selectable_label(*bold, RichText::new("B").strong()).on_hover_text("Bold").clicked() {
                        *bold = !*bold;
                        *dirty = true;
                    }
                    if ui.selectable_label(*italic, RichText::new("I").italics()).on_hover_text("Italic").clicked() {
                        *italic = !*italic;
                        *dirty = true;
                    }
                    let has_bg = bg_color.is_some();
                    if ui.selectable_label(has_bg, "Card").on_hover_text("Toggle soft note background fill").clicked() {
                        *bg_color = if has_bg {
                            None
                        } else {
                            Some(Rgba::new(255, 251, 224, 225))
                        };
                        *dirty = true;
                    }
                    ui.separator();
                    if ui.small_button("A-").clicked() {
                        *font_size = (*font_size - 2.0).clamp(10.0, 48.0);
                        *dirty = true;
                    }
                    ui.label(RichText::new(format!("{}pt", *font_size as u32)).size(11.5).strong());
                    if ui.small_button("A+").clicked() {
                        *font_size = (*font_size + 2.0).clamp(10.0, 48.0);
                        *dirty = true;
                    }
                    ui.separator();
                    for col in [
                        Rgba::BLACK_PEN,
                        Rgba::BLUE_PEN,
                        Rgba::RED_INK,
                        Rgba::GREEN_INK,
                        Rgba::PURPLE_INK,
                        Rgba::WHITE_INK,
                    ] {
                        let is_sel = *color == col;
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::splat(if touch_mode { 22.0 } else { 17.0 }),
                            Sense::click(),
                        );
                        ui.painter().circle_filled(r.center(), if touch_mode { 8.0 } else { 6.0 }, col.opaque());
                        if is_sel {
                            ui.painter().circle_stroke(
                                r.center(),
                                if touch_mode { 10.0 } else { 8.0 },
                                Stroke::new(1.8_f32, p.accent),
                            );
                        }
                        if resp.clicked() {
                            *color = col;
                            *dirty = true;
                        }
                    }
                    ui.separator();
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Done").size(12.0).color(p.accent_text))
                                .fill(p.accent)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(5)),
                        )
                        .on_hover_text("Finish editing text (Esc)")
                        .clicked()
                    {
                        events.push(ReaderEvent::CommitWriteText);
                    }
                    if toolbar_icon_btn(ui, icons::TRASH, false, true, p, false, "Delete text box").clicked() {
                        events.push(ReaderEvent::DeleteAnnotation(annot_id));
                    }
                });
            });
        });

    Area::new(Id::new(("win11_write_box", annot_id)))
        .fixed_pos(screen_rect.left_top())
        .order(Order::Foreground)
        .show(ctx, |ui| {
            let box_bg = bg_color
                .map(|b| b.to_color32())
                .unwrap_or(Color32::from_rgba_unmultiplied(255, 255, 255, 22));
            egui::Frame::NONE
                .fill(box_bg)
                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.8)))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    let edit = egui::TextEdit::multiline(text)
                        .font(font_id_for_freetext(*font_family, (*font_size * scale).max(11.0)))
                        .text_color(color.to_color32())
                        .frame(false)
                        .hint_text("Type directly on PDF...")
                        .desired_width(screen_rect.width().max(190.0))
                        .desired_rows(1);
                    let resp = ui.add(edit);
                    if *just_created {
                        resp.request_focus();
                        *just_created = false;
                    }
                    if resp.changed() {
                        *dirty = true;
                        rect.h = (resp.rect.height() / scale.max(0.25)).max(28.0);
                        rect.w = (resp.rect.width() / scale.max(0.25)).max(160.0);
                    }
                });
        });
}

fn tool_glyph_and_underline(tool: Tool, prefs: &AppPrefs, is_dark: bool) -> (&'static str, Option<Color32>) {
    match tool {
        Tool::Select => (icons::POINTER, None),
        Tool::Highlight1 => (icons::HIGHLIGHT, Some(prefs.hl1.color.opaque())),
        Tool::Highlight2 => (icons::HIGHLIGHT, Some(prefs.hl2.color.opaque())),
        Tool::Underline1 => (icons::UNDERLINE, Some(prefs.ul1.color.opaque())),
        Tool::Pen1 => (icons::PEN_TIP, Some(prefs.pen1.color.opaque())),
        Tool::Pen2 => {
            let col = if is_dark && prefs.pen2.color == Rgba::BLACK_PEN {
                Color32::from_rgb(225, 225, 225)
            } else {
                prefs.pen2.color.opaque()
            };
            (icons::PEN_TIP, Some(col))
        }
        Tool::Eraser => (icons::ERASER, None),
        Tool::Rectangle => (icons::SQUARE, Some(prefs.shape_color.opaque())),
        Tool::Ellipse => (icons::CIRCLE, Some(prefs.shape_color.opaque())),
        Tool::Arrow => (icons::ARROW_RIGHT, Some(prefs.shape_color.opaque())),
        Tool::WriteText => (icons::TEXT, None),
        Tool::StickyNote => (icons::NOTE, Some(Rgba::ORANGE_NOTE.opaque())),
        Tool::Callout => (icons::CALLOUT, Some(prefs.shape_color.opaque())),
        Tool::Redact => (icons::REDACT, Some(Rgba::RED_INK.opaque())),
    }
}

/// Renders collapsible, inline-editable Sticky Note popups when expanded on a page (#16).
#[allow(clippy::too_many_arguments)]
pub fn draw_expanded_sticky_notes(
    ctx: &egui::Context,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    page_idx: usize,
    annotations: &mut [Annotation],
    dirty: &mut bool,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    for annot in annotations.iter_mut() {
        if annot.is_deleted || annot.page_index != page_idx {
            continue;
        }
        let aid = annot.id;
        let AnnotationKind::StickyNote {
            pos,
            text,
            color,
            expanded,
        } = &mut annot.kind
        else {
            continue;
        };
        if !*expanded {
            continue;
        }
        let pin_r = PdfRect::new(pos.x, pos.y, 24.0, 24.0).to_screen(origin, scale, page_w, page_h, rot);
        let screen = ctx.screen_rect();
        let card_pos = Pos2::new(
            (pin_r.right() + 8.0).clamp(12.0, (screen.right() - 248.0).max(12.0)),
            (pin_r.top() - 6.0).clamp(52.0, (screen.bottom() - 150.0).max(52.0)),
        );
        Area::new(Id::new(("win11_sticky_popup", aid)))
            .fixed_pos(card_pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                fluent_acrylic_frame(p, 10, 10, 8).show(ui, |ui| {
                    ui.set_width(222.0);
                    ui.horizontal(|ui| {
                        ui.label(icon_text(icons::NOTE, 13.0, color.opaque()));
                        ui.label(RichText::new("Sticky Note").strong().size(12.0).color(p.text_primary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new(icon_text(icons::CANCEL, 10.0, p.text_secondary)).frame(false))
                                .on_hover_text("Collapse note")
                                .clicked()
                            {
                                *expanded = false;
                            }
                            if ui
                                .add(egui::Button::new(icon_text(icons::TRASH, 10.5, p.danger)).frame(false))
                                .on_hover_text("Delete sticky note")
                                .clicked()
                            {
                                events.push(ReaderEvent::DeleteAnnotation(aid));
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let resp = ui.add(
                        egui::TextEdit::multiline(text)
                            .desired_width(218.0)
                            .desired_rows(3)
                            .hint_text("Write your study note..."),
                    );
                    if resp.changed() {
                        *dirty = true;
                        annot.is_modified = true;
                    }
                });
            });
    }
}

/// Interactive AcroForm Overlay (#13): renders native Text inputs, Checkboxes, Radios, ComboBoxes
/// and clickable Signature boxes directly on top of PDF form widgets!
#[allow(clippy::too_many_arguments)]
pub fn draw_page_form_fields(
    ctx: &egui::Context,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    page_idx: usize,
    fields: &mut [FormFieldInfo],
    dirty: &mut bool,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    let screen = ctx.screen_rect();
    for field in fields.iter_mut() {
        if field.page_index != page_idx {
            continue;
        }
        let sr = field.rect.to_screen(origin, scale, page_w, page_h, rot);
        if !screen.intersects(sr) || sr.width() < 8.0 || sr.height() < 8.0 {
            continue;
        }
        let fid = Id::new(("acroform", page_idx, field.annot_index));
        Area::new(fid)
            .fixed_pos(sr.min)
            .order(Order::Middle)
            .show(ctx, |ui| {
                ui.set_min_size(sr.size());
                ui.set_max_size(sr.size());
                match field.kind {
                    FormFieldKind::Text => {
                        let resp = ui.add_enabled(
                            !field.read_only,
                            egui::TextEdit::singleline(&mut field.text_value)
                                .desired_width(sr.width().max(24.0))
                                .font(FontId::proportional((sr.height() * 0.62).clamp(9.0, 16.0)))
                                .hint_text(&field.name),
                        );
                        if resp.changed() {
                            field.modified = true;
                            *dirty = true;
                        }
                    }
                    FormFieldKind::Checkbox | FormFieldKind::Radio => {
                        if ui
                            .add_enabled(!field.read_only, egui::Checkbox::without_text(&mut field.checked))
                            .on_hover_text(&field.name)
                            .changed()
                        {
                            field.modified = true;
                            *dirty = true;
                        }
                    }
                    FormFieldKind::ComboBox | FormFieldKind::ListBox => {
                        egui::ComboBox::from_id_salt(("acro_combo", page_idx, field.annot_index))
                            .width(sr.width().max(64.0))
                            .selected_text(if field.text_value.is_empty() {
                                field.name.as_str()
                            } else {
                                field.text_value.as_str()
                            })
                            .show_ui(ui, |ui| {
                                for opt in &field.options {
                                    if ui
                                        .selectable_value(&mut field.text_value, opt.clone(), opt)
                                        .changed()
                                    {
                                        field.modified = true;
                                        *dirty = true;
                                    }
                                }
                            });
                    }
                    FormFieldKind::Signature => {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("{} Sign", icons::SIGNATURE))
                                        .size(11.0)
                                        .color(p.accent),
                                )
                                .fill(p.accent.gamma_multiply(0.10))
                                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)))
                                .min_size(sr.size()),
                            )
                            .on_hover_text("Click to sign with XP-Pen or saved signature")
                            .clicked()
                        {
                            events.push(ReaderEvent::OpenSignaturePad);
                        }
                    }
                }
            });
    }
}

/// Customizable Full-Pill Floating Quick-Annotation Capsule (`1`–`9`),
/// with 10-color + Black & Custom Color Picker flyouts for Highlighters, Underline, Pens & Rich Shapes!
#[allow(clippy::too_many_arguments)]
pub fn draw_floating_annotation_bar(
    ctx: &egui::Context,
    active_tool: Tool,
    prefs: &mut AppPrefs,
    palette_open: &mut bool,
    bar_offset: &mut Vec2,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    let touch = prefs.touch_mode;
    let btn_w = if touch { 42.0_f32 } else { 36.0_f32 };
    let btn_h = if touch { 40.0_f32 } else { 34.0_f32 };
    let pill_r = if touch { 25u8 } else { 22u8 };
    let slots = prefs.shortcut_slots;
    // Automatically shift left slightly on compact/high-DPI viewports so the floating
    // annotation bar never overlaps the bottom-right Floating Mini-Status Capsule (#27).
    let screen_w = ctx.screen_rect().width();
    let est_half_w = if touch { 252.0_f32 } else { 218.0_f32 };
    let capsule_reserved = if touch { 320.0_f32 } else { 292.0_f32 };
    let auto_shift_x = ((screen_w - capsule_reserved) - (screen_w * 0.5 + est_half_w)).min(0.0);

    let bar_resp = Area::new(Id::new("win11_floating_quick_bar"))
        .anchor(
            Align2::CENTER_BOTTOM,
            Vec2::new(auto_shift_x + bar_offset.x, -20.0 + bar_offset.y),
        )
        .order(Order::Foreground)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, pill_r, 8, 5).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = if touch { 3.0 } else { 2.0 };

                    let (grip_rect, grip_resp) =
                        ui.allocate_exact_size(Vec2::new(18.0, btn_h), Sense::click_and_drag());
                    ui.painter().text(
                        grip_rect.center(),
                        Align2::CENTER_CENTER,
                        icons::GRIP,
                        FontId::new(11.0, FontFamily::Name("FluentIcons".into())),
                        p.text_secondary.gamma_multiply(0.75),
                    );
                    if grip_resp.dragged() {
                        *bar_offset += grip_resp.drag_delta();
                    }
                    if grip_resp.double_clicked() {
                        *bar_offset = Vec2::ZERO;
                    }
                    grip_resp.on_hover_text("Drag to move floating toolbar (double-click to re-center)");

                    for (idx, tool) in slots.iter().copied().enumerate() {
                        if matches!(idx, 1 | 3 | 5 | 6 | 8) {
                            commandbar_divider(ui, p, 20.0);
                        }
                        let (glyph, underline) = tool_glyph_and_underline(tool, prefs, p.is_dark);
                        let is_active = active_tool == tool;
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                        let center = r.center();
                        let circle_r = (btn_h * 0.5).min(btn_w * 0.5);

                        if is_active {
                            ui.painter().circle_filled(center, circle_r, p.accent);
                        } else if resp.is_pointer_button_down_on() {
                            ui.painter().circle_filled(center, circle_r, p.control_active);
                        } else if resp.hovered() {
                            ui.painter().circle_filled(center, circle_r, p.control_hover);
                        }

                        let fg = if is_active { p.accent_text } else { p.text_primary };
                        let icon_offset_y = if underline.is_some() { -2.5 } else { 0.0 };
                        ui.painter().text(
                            Pos2::new(center.x - 1.0, center.y + icon_offset_y),
                            Align2::CENTER_CENTER,
                            glyph,
                            FontId::new(if touch { 16.0 } else { 14.0 }, FontFamily::Name("FluentIcons".into())),
                            fg,
                        );

                        if let Some(col) = underline {
                            let bar = Rect::from_center_size(
                                Pos2::new(center.x - 1.0, r.bottom() - 5.5),
                                Vec2::new(16.0, 3.2),
                            );
                            ui.painter().rect_filled(bar, CornerRadius::same(2), col);
                        }

                        ui.painter().text(
                            Pos2::new(r.right() - 4.0, r.top() + 3.0),
                            Align2::RIGHT_TOP,
                            format!("{}", idx + 1),
                            FontId::proportional(8.5),
                            if is_active {
                                p.accent_text.gamma_multiply(0.85)
                            } else {
                                p.text_secondary.gamma_multiply(0.75)
                            },
                        );

                        let configurable = matches!(
                            tool,
                            Tool::Highlight1
                                | Tool::Highlight2
                                | Tool::Underline1
                                | Tool::Pen1
                                | Tool::Pen2
                                | Tool::Rectangle
                                | Tool::Ellipse
                                | Tool::Arrow
                        );
                        let tip = if configurable {
                            format!("{} (Key: {} — click again for Colors & Style)", tool.label(), idx + 1)
                        } else {
                            format!("{} (Key: {})", tool.label(), idx + 1)
                        };
                        if resp.on_hover_text(tip).clicked() {
                            if is_active && configurable {
                                *palette_open = !*palette_open;
                            } else {
                                events.push(ReaderEvent::SelectTool(tool));
                                *palette_open = false;
                            }
                        }
                    }
                });
            });
        });

    // Sleek Color, Mode & Style Flyout directly above the floating capsule
    if *palette_open {
        let bar_rect = bar_resp.response.rect;
        let pop_pos = Pos2::new((bar_rect.center().x - 168.0).max(16.0), (bar_rect.top() - 164.0).max(88.0));
        Area::new(Id::new("win11_brush_flyout"))
            .fixed_pos(pop_pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                fluent_acrylic_frame(p, 10, 12, 10).show(ui, |ui| {
                    match active_tool {
                        Tool::Highlight1 | Tool::Highlight2 => {
                            let preset = if active_tool == Tool::Highlight2 {
                                &mut prefs.hl2
                            } else {
                                &mut prefs.hl1
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Highlighter").strong().size(12.5).color(p.text_primary));
                                ui.add_space(6.0);
                                if ui.selectable_label(preset.mode == HighlighterMode::TextSnap, "Text-Snap").clicked() {
                                    preset.mode = HighlighterMode::TextSnap;
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                                if ui.selectable_label(preset.mode == HighlighterMode::Freehand, "Freehand").clicked() {
                                    preset.mode = HighlighterMode::Freehand;
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    *palette_open = false;
                                }
                            });
                            ui.add_space(6.0);
                            draw_color_swatch_grid(ui, &Rgba::HIGHLIGHT_PALETTE, &mut preset.color, true, p, events);
                            if preset.mode == HighlighterMode::Freehand {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Width:").size(12.0).color(p.text_secondary));
                                    if ui.add(egui::Slider::new(&mut preset.thickness, 8.0..=32.0)).changed() {
                                        events.push(ReaderEvent::PrefsChanged);
                                    }
                                });
                            }
                        }
                        Tool::Underline1 => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Underline").strong().size(12.5).color(p.text_primary));
                                ui.add_space(6.0);
                                if ui.selectable_label(prefs.ul1.mode == HighlighterMode::TextSnap, "Text-Snap").clicked() {
                                    prefs.ul1.mode = HighlighterMode::TextSnap;
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                                if ui.selectable_label(prefs.ul1.mode == HighlighterMode::Freehand, "Freehand").clicked() {
                                    prefs.ul1.mode = HighlighterMode::Freehand;
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    *palette_open = false;
                                }
                            });
                            ui.add_space(6.0);
                            draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut prefs.ul1.color, false, p, events);
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Thickness:").size(12.0).color(p.text_secondary));
                                if ui.add(egui::Slider::new(&mut prefs.ul1.thickness, 1.0..=6.0)).changed() {
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                            });
                        }
                        Tool::Pen1 | Tool::Pen2 => {
                            let preset = if active_tool == Tool::Pen2 {
                                &mut prefs.pen2
                            } else {
                                &mut prefs.pen1
                            };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Pen Style").strong().size(12.5).color(p.text_primary));
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    *palette_open = false;
                                }
                            });
                            ui.add_space(6.0);
                            draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut preset.color, false, p, events);
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Width:").size(12.0).color(p.text_secondary));
                                if ui.add(egui::Slider::new(&mut preset.thickness, 1.0..=12.0)).changed() {
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                            });
                        }
                        Tool::Rectangle | Tool::Arrow | Tool::Ellipse => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Shape Style").strong().size(12.5).color(p.text_primary));
                                if toolbar_icon_btn(ui, icons::CANCEL, false, true, p, false, "Close").clicked() {
                                    *palette_open = false;
                                }
                            });
                            ui.add_space(6.0);
                            draw_color_swatch_grid(ui, &Rgba::PEN_PALETTE, &mut prefs.shape_color, false, p, events);
                            ui.add_space(5.0);
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut prefs.shape_dashed, "Dashed").changed() {
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                                let mut has_fill = prefs.shape_fill.is_some();
                                if ui.checkbox(&mut has_fill, "Soft Fill").changed() {
                                    prefs.shape_fill = if has_fill {
                                        Some(prefs.shape_color.with_alpha(55))
                                    } else {
                                        None
                                    };
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Opacity:").size(11.5).color(p.text_secondary));
                                if ui.add(egui::Slider::new(&mut prefs.shape_opacity, 0.25..=1.0)).changed() {
                                    events.push(ReaderEvent::PrefsChanged);
                                }
                            });
                        }
                        _ => {
                            *palette_open = false;
                        }
                    }
                });
            });
    }
}

/// Reusable 10-color swatch strip (with Red, Green, Black, etc.) + native Custom Color Picker!
pub fn draw_color_swatch_grid(
    ui: &mut egui::Ui,
    palette: &[Rgba],
    current: &mut Rgba,
    preserve_hl_alpha: bool,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for &col in palette {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            ui.painter().circle_filled(r.center(), 9.0, col.opaque());
            // Subtle outline around black/white swatches so they remain clearly visible in both themes
            ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(0.8_f32, p.border_strong));
            if current.r == col.r && current.g == col.g && current.b == col.b {
                ui.painter().circle_stroke(r.center(), 11.2, Stroke::new(2.0_f32, p.accent));
            }
            if resp.on_hover_text(col.color_name()).clicked() {
                *current = col;
                events.push(ReaderEvent::PrefsChanged);
            }
        }
        // Custom arbitrary color picker button!
        let mut srgb = [current.r, current.g, current.b];
        if ui
            .color_edit_button_srgb(&mut srgb)
            .on_hover_text("Pick any custom color")
            .changed()
        {
            let a = if preserve_hl_alpha { 170 } else { 255 };
            *current = Rgba::new(srgb[0], srgb[1], srgb[2], a);
            events.push(ReaderEvent::PrefsChanged);
        }
    });
}

/// Sleek XP-Pen / Keyboard (`Q`) Radial Quick-Wheel right at the pen tip (#4)!
pub fn draw_radial_quick_wheel(
    ctx: &egui::Context,
    wheel: &mut RadialWheelState,
    active_tool: Tool,
    prefs: &AppPrefs,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    if !wheel.open {
        return;
    }

    let items: [(Tool, &str, &str); 6] = [
        (Tool::Select, icons::POINTER, "Select"),
        (Tool::Highlight1, icons::HIGHLIGHT, "Highlight"),
        (Tool::Underline1, icons::UNDERLINE, "Underline"),
        (Tool::Pen1, icons::PEN_TIP, "Pen 1"),
        (Tool::Pen2, icons::PEN_TIP, "Pen 2"),
        (Tool::Eraser, icons::ERASER, "Eraser"),
    ];

    let radius = 74.0_f32;
    let screen = ctx.screen_rect();
    let center = Pos2::new(
        wheel.center.x.clamp(screen.left() + radius + 24.0, screen.right() - radius - 24.0),
        wheel.center.y.clamp(screen.top() + radius + 24.0, screen.bottom() - radius - 24.0),
    );
    let area_rect = Rect::from_center_size(center, Vec2::splat((radius + 34.0) * 2.0));

    Area::new(Id::new("win11_xppen_radial_wheel"))
        .fixed_pos(area_rect.min)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(area_rect.size(), Sense::hover());
            let c = rect.center();
            // Outer subtle translucent ring
            ui.painter().circle_filled(c, radius + 26.0, p.acrylic_bg.gamma_multiply(0.92));
            ui.painter().circle_stroke(c, radius + 26.0, Stroke::new(1.0_f32, p.border_subtle));
            ui.painter().circle_filled(c, 22.0, p.card_bg);
            ui.painter().circle_stroke(c, 22.0, Stroke::new(1.0_f32, p.border_subtle));
            ui.painter().text(
                c,
                Align2::CENTER_CENTER,
                "Tools",
                FontId::proportional(10.0),
                p.text_secondary,
            );

            for (i, (tool, glyph, label)) in items.iter().enumerate() {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32 / items.len() as f32) * std::f32::consts::TAU;
                let node_c = Pos2::new(c.x + radius * angle.cos(), c.y + radius * angle.sin());
                let node_r = Rect::from_center_size(node_c, Vec2::splat(46.0));
                let resp = ui.interact(node_r, ui.id().with(("radial_tool", i)), Sense::click());
                let is_active = active_tool == *tool;
                let fill = if is_active {
                    p.accent
                } else if resp.hovered() {
                    p.control_hover
                } else {
                    p.card_bg
                };
                ui.painter().circle_filled(node_c, 22.0, fill);
                ui.painter().circle_stroke(
                    node_c,
                    22.0,
                    Stroke::new(1.0_f32, if resp.hovered() { p.accent } else { p.border_subtle }),
                );
                let fg = if is_active { p.accent_text } else { p.text_primary };
                ui.painter().text(
                    Pos2::new(node_c.x, node_c.y - 4.0),
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::new(14.5, FontFamily::Name("FluentIcons".into())),
                    fg,
                );
                let (_, dot_col) = tool_glyph_and_underline(*tool, prefs, p.is_dark);
                if let Some(dc) = dot_col {
                    ui.painter().circle_filled(Pos2::new(node_c.x + 12.0, node_c.y - 12.0), 4.0, dc);
                }
                ui.painter().text(
                    Pos2::new(node_c.x, node_c.y + 11.0),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(9.0),
                    fg,
                );
                if resp.clicked() {
                    events.push(ReaderEvent::SelectTool(*tool));
                    wheel.open = false;
                }
            }
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (ctx.input(|i| i.pointer.primary_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pt| pt.distance(center) > radius + 34.0))
    {
        wheel.open = false;
    }
}

/// Bottom-Right Floating Glassmorphic Mini-Status Capsule (`Page 14 / 320 · 115% · − + · FitW · FitP`) (#27).
#[allow(clippy::too_many_arguments)]
pub fn draw_floating_zoom_bar(
    ctx: &egui::Context,
    current_page: usize,
    total_pages: usize,
    zoom_percent: u32,
    fit_mode: ZoomFitMode,
    p: &FluentPalette,
    touch_mode: bool,
    events: &mut Vec<ReaderEvent>,
) {
    let h = if touch_mode { 36.0 } else { 30.0 };
    let pill_r = if touch_mode { 22u8 } else { 19u8 };
    Area::new(Id::new("win11_floating_zoom_bar"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -18.0))
        .order(Order::Foreground)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, pill_r, 10, 4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if total_pages > 0 {
                        ui.label(
                            RichText::new(format!("Page {} / {total_pages}", current_page + 1))
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                        commandbar_divider(ui, p, 16.0);
                    }
                    if toolbar_icon_btn(ui, icons::MINUS, false, true, p, touch_mode, "Zoom out (Ctrl+-)").clicked() {
                        events.push(ReaderEvent::ZoomOut);
                    }
                    let pct_btn = ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{zoom_percent}%"))
                                    .size(12.5)
                                    .strong()
                                    .color(p.text_primary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(12))
                            .min_size(Vec2::new(48.0, h)),
                        )
                        .on_hover_text("Reset zoom to 100% (Ctrl+0)");
                    if pct_btn.clicked() {
                        events.push(ReaderEvent::ResetZoom);
                    }
                    if toolbar_icon_btn(ui, icons::ADD, false, true, p, touch_mode, "Zoom in (Ctrl++)").clicked() {
                        events.push(ReaderEvent::ZoomIn);
                    }
                    commandbar_divider(ui, p, 16.0);
                    if toolbar_icon_btn(
                        ui,
                        icons::FIT_WIDTH,
                        fit_mode == ZoomFitMode::FitWidth,
                        true,
                        p,
                        touch_mode,
                        "Fit to width",
                    )
                    .clicked()
                    {
                        events.push(ReaderEvent::SetFitMode(ZoomFitMode::FitWidth));
                    }
                    if toolbar_icon_btn(
                        ui,
                        icons::FIT_PAGE,
                        fit_mode == ZoomFitMode::FitPage,
                        true,
                        p,
                        touch_mode,
                        "Fit to page",
                    )
                    .clicked()
                    {
                        events.push(ReaderEvent::SetFitMode(ZoomFitMode::FitPage));
                    }
                });
            });
        });
}

fn context_action_icon(action: &ContextAction) -> &'static str {
    match action {
        ContextAction::HighlightYellow | ContextAction::HighlightGreen => icons::HIGHLIGHT,
        ContextAction::UnderlineTool => icons::UNDERLINE,
        ContextAction::WriteTextHere => icons::TEXT,
        ContextAction::AddStickyNote => icons::NOTE,
        ContextAction::PasteClipboardImage => icons::IMAGE,
        ContextAction::RunOcrPage => icons::OCR,
        ContextAction::SelectTool(Tool::Eraser) => icons::ERASER,
        ContextAction::SelectTool(Tool::Pen1 | Tool::Pen2) => icons::PEN,
        ContextAction::SelectTool(_) => icons::SHAPES,
        ContextAction::ZoomIn => icons::ZOOM_IN,
        ContextAction::ZoomOut => icons::ZOOM_OUT,
        ContextAction::QuickStamp(_) => icons::EDIT,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_fluent_menu_row(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    glyph: &str,
    icon_col: Color32,
    label: &str,
    shortcut: &str,
    font_size: f32,
    p: &FluentPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), p.control_active);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), p.control_hover);
    }

    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph,
        FontId::new((font_size + 0.5).clamp(12.0, 18.0), FontFamily::Name("FluentIcons".into())),
        icon_col,
    );

    let right_margin = if shortcut.is_empty() { 10.0 } else { 58.0 };
    let text_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 30.0, rect.top()),
        Pos2::new((rect.right() - right_margin).max(rect.left() + 40.0), rect.bottom()),
    );
    ui.painter().with_clip_rect(text_clip).text(
        Pos2::new(text_clip.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(font_size),
        p.text_primary,
    );

    if !shortcut.is_empty() {
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::proportional((font_size - 1.5).max(10.5)),
            p.text_secondary,
        );
    }
    resp
}

/// Native Windows 11 Fluent Context Menu: Copy / Highlight / Underline / Read selection,
/// Change Color swatches (including Red, Green, Black) + Delete on clicked annotations,
/// customizable items, drag-to-resize grip & editor!
#[allow(clippy::too_many_arguments)]
pub fn draw_context_menu(
    ctx: &egui::Context,
    menu: &mut ContextMenuState,
    config: &mut ContextMenuConfig,
    has_text_selection: bool,
    p: &FluentPalette,
    touch_mode: bool,
    events: &mut Vec<ReaderEvent>,
) {
    if menu.open {
        let screen = ctx.screen_rect();
        let menu_w = config.width.clamp(220.0, 480.0);
        let pos = Pos2::new(
            menu.screen_pos.x.min(screen.right() - menu_w - 16.0).max(8.0),
            menu.screen_pos.y.min(screen.bottom() - 300.0).max(8.0),
        );

        let area_resp = Area::new(Id::new("win11_pdf_context_menu"))
            .fixed_pos(pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                fluent_acrylic_frame(p, 10, 6, 6).show(ui, |ui| {
                    ui.set_width(menu_w);
                    let row_h = if touch_mode { 36.0 } else { 30.0 };
                    let row_w = menu_w - 2.0;

                    egui::ScrollArea::vertical()
                        .max_height(config.max_height)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;

                            // 1. Dynamic context-aware section when text is selected!
                            if has_text_selection {
                                if draw_fluent_menu_row(
                                    ui, row_w, row_h, icons::COPY, p.accent, "Copy selected text", "Ctrl+C", config.font_size, p,
                                ).clicked() {
                                    events.push(ReaderEvent::CopySelectedText);
                                    menu.open = false;
                                }
                                if draw_fluent_menu_row(
                                    ui, row_w, row_h, icons::HIGHLIGHT, p.accent, "Highlight selection", "", config.font_size, p,
                                ).clicked() {
                                    events.push(ReaderEvent::HighlightSelectedText);
                                    menu.open = false;
                                }
                                if draw_fluent_menu_row(
                                    ui, row_w, row_h, icons::UNDERLINE, p.accent, "Underline selection", "", config.font_size, p,
                                ).clicked() {
                                    events.push(ReaderEvent::UnderlineSelectedText);
                                    menu.open = false;
                                }
                                if draw_fluent_menu_row(
                                    ui, row_w, row_h, icons::SPEAKER, p.accent, "Read selection aloud", "", config.font_size, p,
                                ).clicked() {
                                    events.push(ReaderEvent::ReadAloudSelectedText);
                                    menu.open = false;
                                }
                                ui.add_space(2.0);
                                ui.separator();
                                ui.add_space(2.0);
                            }

                            // 2. Dynamic context-aware section when right-clicking an annotation (Recolor + Edit + Delete)!
                            if let Some(hit_id) = menu.hit_annot_id {
                                if menu.hit_can_recolor {
                                    ui.horizontal(|ui| {
                                        ui.add_space(8.0);
                                        ui.label(RichText::new("Color:").size(11.5).color(p.text_secondary));
                                    });
                                    let swatches = if menu.hit_is_highlight {
                                        &Rgba::HIGHLIGHT_PALETTE[..]
                                    } else {
                                        &Rgba::PEN_PALETTE[..]
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add_space(8.0);
                                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                        for &col in swatches {
                                            let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                            ui.painter().circle_filled(cr.center(), 7.5, col.opaque());
                                            ui.painter().circle_stroke(cr.center(), 7.5, Stroke::new(0.8_f32, p.border_strong));
                                            if cresp.on_hover_text(col.color_name()).clicked() {
                                                events.push(ReaderEvent::RecolorAnnotation(hit_id, col));
                                                menu.open = false;
                                            }
                                        }
                                    });
                                    ui.add_space(3.0);
                                }
                                if menu.hit_is_freetext {
                                    if draw_fluent_menu_row(
                                        ui, row_w, row_h, icons::EDIT, p.accent, "Edit text box", "", config.font_size, p,
                                    ).clicked() {
                                        events.push(ReaderEvent::EditExistingFreeText(hit_id));
                                        menu.open = false;
                                    }
                                }
                                if draw_fluent_menu_row(
                                    ui, row_w, row_h, icons::TRASH, p.danger, "Delete annotation", "Del", config.font_size, p,
                                ).clicked() {
                                    events.push(ReaderEvent::DeleteAnnotation(hit_id));
                                    menu.open = false;
                                }
                                ui.add_space(2.0);
                                ui.separator();
                                ui.add_space(2.0);
                            }

                            // 3. User-customizable actions
                            for item in &config.items {
                                if !item.enabled {
                                    continue;
                                }
                                let icon_col = match item.action {
                                    ContextAction::HighlightYellow => Rgba::HL_YELLOW.opaque(),
                                    ContextAction::HighlightGreen => Rgba::HL_GREEN.opaque(),
                                    ContextAction::UnderlineTool => Rgba::RED_INK.opaque(),
                                    ContextAction::RunOcrPage => p.accent,
                                    _ => p.text_secondary,
                                };
                                if draw_fluent_menu_row(
                                    ui,
                                    row_w,
                                    row_h,
                                    context_action_icon(&item.action),
                                    icon_col,
                                    &item.label,
                                    &item.shortcut,
                                    config.font_size,
                                    p,
                                )
                                .clicked()
                                {
                                    events.push(ReaderEvent::RunContextAction(
                                        item.action.clone(),
                                        menu.pdf_page,
                                        menu.pdf_pt,
                                    ));
                                    menu.open = false;
                                }
                            }
                        });

                    ui.add_space(2.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if draw_fluent_menu_row(
                            ui,
                            (row_w - 22.0).max(120.0),
                            26.0,
                            icons::EDIT,
                            p.text_secondary,
                            "Customize menu...",
                            "",
                            12.0,
                            p,
                        )
                        .clicked()
                        {
                            menu.open = false;
                            menu.editor_open = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let grip = ui
                                .add(
                                    egui::Label::new(RichText::new("◢").size(13.0).color(p.text_secondary))
                                        .sense(Sense::drag()),
                                )
                                .on_hover_text("Drag to resize menu");
                            if grip.dragged() {
                                let d = grip.drag_delta();
                                config.width = (config.width + d.x).clamp(220.0, 480.0);
                                config.max_height = (config.max_height + d.y).clamp(180.0, 640.0);
                                events.push(ReaderEvent::ContextConfigChanged);
                            }
                        });
                    });
                });
            });

        if ctx.input(|i| i.pointer.primary_pressed()) {
            if let Some(p_pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area_resp.response.rect.contains(p_pos) {
                    menu.open = false;
                }
            }
        }
    }

    if menu.editor_open {
        let mut open = true;
        egui::Window::new("Customize Context Menu")
            .open(&mut open)
            .resizable(true)
            .default_width(430.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Menu Width:");
                    if ui.add(egui::Slider::new(&mut config.width, 200.0..=480.0)).changed() {
                        events.push(ReaderEvent::ContextConfigChanged);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Max Height:");
                    if ui.add(egui::Slider::new(&mut config.max_height, 180.0..=640.0)).changed() {
                        events.push(ReaderEvent::ContextConfigChanged);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Text Size:");
                    if ui.add(egui::Slider::new(&mut config.font_size, 11.0..=20.0)).changed() {
                        events.push(ReaderEvent::ContextConfigChanged);
                    }
                });

                ui.separator();
                ui.label(RichText::new("Add Custom Quick-Text Stamp").strong());
                ui.horizontal(|ui| {
                    ui.add_sized([145.0, 26.0], egui::TextEdit::singleline(&mut menu.new_label).hint_text("Menu label"));
                    ui.add_sized([145.0, 26.0], egui::TextEdit::singleline(&mut menu.new_stamp).hint_text("Stamp text"));
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Add").size(12.0).color(p.accent_text))
                                .fill(p.accent)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(5)),
                        )
                        .clicked()
                    {
                        let lbl = menu.new_label.trim().to_string();
                        let st = menu.new_stamp.trim().to_string();
                        if !lbl.is_empty() && !st.is_empty() {
                            let next_id = config.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                            config.items.push(ContextMenuItem {
                                id: next_id,
                                label: lbl,
                                shortcut: String::new(),
                                enabled: true,
                                action: ContextAction::QuickStamp(st),
                            });
                            menu.new_label.clear();
                            menu.new_stamp.clear();
                            events.push(ReaderEvent::ContextConfigChanged);
                        }
                    }
                });

                ui.separator();
                let mut remove_idx = None;
                let mut swap_pair = None;
                let len = config.items.len();
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for (i, item) in config.items.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut item.enabled, "").changed() {
                                events.push(ReaderEvent::ContextConfigChanged);
                            }
                            if ui.text_edit_singleline(&mut item.label).changed() {
                                events.push(ReaderEvent::ContextConfigChanged);
                            }
                            if i > 0 && ui.small_button("▲").clicked() {
                                swap_pair = Some((i, i - 1));
                            }
                            if i + 1 < len && ui.small_button("▼").clicked() {
                                swap_pair = Some((i, i + 1));
                            }
                            if ui.small_button("✕").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    }
                });
                if let Some((a, b)) = swap_pair {
                    config.items.swap(a, b);
                    events.push(ReaderEvent::ContextConfigChanged);
                }
                if let Some(i) = remove_idx {
                    config.items.remove(i);
                    events.push(ReaderEvent::ContextConfigChanged);
                }
            });
        if !open {
            menu.editor_open = false;
        }
    }
}

/// Sleek Microsoft Edge-style mini action bar floating right above selected text:
/// Copy (`Ctrl+C`), Highlight (text-snap), Underline (text-snap!), and Read Aloud!
#[allow(clippy::too_many_arguments)]
pub fn draw_text_selection_pill(
    ctx: &egui::Context,
    origin: Pos2,
    scale: f32,
    page_w: f32,
    page_h: f32,
    rot: u16,
    sel: &TextSelection,
    p: &FluentPalette,
    events: &mut Vec<ReaderEvent>,
) {
    let Some(first_q) = sel.quads.first() else {
        return;
    };
    let sr = first_q.to_screen(origin, scale, page_w, page_h, rot);
    let screen = ctx.screen_rect();
    let pos = Pos2::new(
        (sr.left()).clamp(12.0, (screen.right() - 340.0).max(12.0)),
        (sr.top() - 44.0).max(86.0),
    );
    Area::new(Id::new("win11_text_sel_pill"))
        .fixed_pos(pos)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            fluent_acrylic_frame(p, 10, 6, 4).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Copy", icons::COPY))
                                    .size(12.0)
                                    .color(p.text_primary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Copy selected text (Ctrl+C)")
                        .clicked()
                    {
                        events.push(ReaderEvent::CopySelectedText);
                    }
                    commandbar_divider(ui, p, 16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Highlight", icons::HIGHLIGHT))
                                    .size(12.0)
                                    .color(p.text_primary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Snap highlight to selected text (locked to text)")
                        .clicked()
                    {
                        events.push(ReaderEvent::HighlightSelectedText);
                    }
                    commandbar_divider(ui, p, 16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Underline", icons::UNDERLINE))
                                    .size(12.0)
                                    .color(p.text_primary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Snap underline to selected text (locked to text)")
                        .clicked()
                    {
                        events.push(ReaderEvent::UnderlineSelectedText);
                    }
                    commandbar_divider(ui, p, 16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Read", icons::SPEAKER))
                                    .size(12.0)
                                    .color(p.accent),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Read selected text aloud")
                        .clicked()
                    {
                        events.push(ReaderEvent::ReadAloudSelectedText);
                    }
                    commandbar_divider(ui, p, 16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}  Define", icons::DEFINE))
                                    .size(12.0)
                                    .color(p.text_primary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Instant definition & translate lookup")
                        .clicked()
                    {
                        events.push(ReaderEvent::DefineSelectedText(pos));
                    }
                });
            });
        });
}
