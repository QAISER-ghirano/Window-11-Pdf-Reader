use std::path::{Path, PathBuf};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::{
    arrow_wings, rotate_pt_fwd, Annotation, AnnotationKind, BookmarkEntry, CharBox, LinkDest,
    PageLink, PageNoteTemplate, PdfPt, PdfRect as AppRect, Rgba, ShapeKind, TextFontFamily,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfSecurityInfo {
    pub is_encrypted: bool,
    pub can_print: bool,
    pub can_copy: bool,
    pub can_annotate: bool,
    pub can_modify: bool,
    pub page_count: usize,
    pub file_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RenderedBitmap {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub page_index: usize,
    #[allow(dead_code)]
    pub snippet: String,
    pub rects: Vec<AppRect>,
}

/// Visual paper color processing mode for rendered PDF pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageTintMode {
    Light,
    DarkInverted,
    Sepia { warmth_pct: u8 },
}

/// Overlay highlight (Text-Snap quads OR Freehand marker stroke) composited in a single
/// anti-aliased rounded-capsule pass with zero muddy overlap darkening!
#[derive(Debug, Clone)]
pub struct MultiplyHighlight {
    pub quads: Vec<AppRect>,
    pub freehand_points: Vec<PdfPt>,
    pub freehand_width: f32,
    pub color: Rgba,
}

/// Page Organizer mutation applied directly & atomically to the live PDF file on disk!
#[derive(Debug, Clone)]
pub enum PageOrganizerOp {
    MovePage { from: usize, to: usize },
    DeletePage { page_index: usize },
    RotatePageCw { page_index: usize },
    InsertNotePage { after_index: usize, template: PageNoteTemplate },
    MergePdf { merge_path: PathBuf, after_index: usize },
}

/// Locates `pdfium.dll` next to the executable, in `bin/pdfium.dll`, or on system PATH.
pub fn bind_pdfium() -> Result<Pdfium, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("pdfium.dll"));
            candidates.push(dir.join("bin").join("pdfium.dll"));
            if let Some(p1) = dir.parent() {
                candidates.push(p1.join("bin").join("pdfium.dll"));
                if let Some(p2) = p1.parent() {
                    candidates.push(p2.join("bin").join("pdfium.dll"));
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("pdfium.dll"));
        candidates.push(cwd.join("bin").join("pdfium.dll"));
    }

    for path in &candidates {
        if path.exists() {
            if let Ok(bindings) = Pdfium::bind_to_library(path) {
                return Ok(Pdfium::new(bindings));
            }
        }
    }

    Pdfium::bind_to_system_library()
        .map(Pdfium::new)
        .map_err(|e| format!("Could not load pdfium.dll (checked {:?}): {e}", candidates))
}

#[allow(dead_code)]
pub enum InspectResult {
    Loaded(LoadedDocInfo),
    PasswordRequired,
    Error(String),
}

pub struct LoadedDocInfo {
    pub page_sizes: Vec<(f32, f32)>,
    pub bookmarks: Vec<BookmarkEntry>,
    pub security: PdfSecurityInfo,
    pub saved_annotations: Vec<Annotation>,
}

/// Extracts non-link saved native annotations from a single open PDF page (for lazy big-book loading).
pub fn inspect_open_doc_page_annotations(
    doc: &PdfDocument<'_>,
    page_index: usize,
) -> Vec<(usize, String, AppRect)> {
    let mut out = Vec::new();
    let Ok(page) = doc.pages().get(page_index as u16) else {
        return out;
    };
    let h = page.height().value;
    for (annot_idx, annot) in page.annotations().iter().enumerate() {
        if let Ok(bounds) = annot.bounds() {
            let subtype = format!("{:?}", annot.annotation_type());
            if subtype.contains("Link") || subtype.contains("Widget") {
                continue;
            }
            out.push((annot_idx, subtype, pdfium_rect_to_top_left(bounds, h)));
        }
    }
    out
}

/// Extracts clickable internal PDF links (TOC, footnotes, cross-refs) & external URLs from a page!
pub fn extract_open_doc_page_links(doc: &PdfDocument<'_>, page_index: usize) -> Vec<PageLink> {
    let mut out = Vec::new();
    let Ok(page) = doc.pages().get(page_index as u16) else {
        return out;
    };
    let page_h = page.height().value;
    let total_pages = doc.pages().len() as usize;

    for link in page.links().iter() {
        let Ok(rect_raw) = link.rect() else {
            continue;
        };
        let rect = pdfium_rect_to_top_left(rect_raw, page_h);
        if rect.w < 2.0 || rect.h < 2.0 {
            continue;
        }

        // 1. Check direct destination first
        if let Some(dest) = link.destination() {
            if let Ok(target) = dest.page_index() {
                let target_idx = (target as usize).min(total_pages.saturating_sub(1));
                out.push(PageLink {
                    rect,
                    dest: LinkDest::InternalPage(target_idx),
                });
                continue;
            }
        }

        // 2. Check action (LocalDestination or URI)
        if let Some(act) = link.action() {
            match act {
                PdfAction::LocalDestination(local) => {
                    if let Ok(dest) = local.destination() {
                        if let Ok(target) = dest.page_index() {
                            let target_idx = (target as usize).min(total_pages.saturating_sub(1));
                            out.push(PageLink {
                                rect,
                                dest: LinkDest::InternalPage(target_idx),
                            });
                        }
                    }
                }
                PdfAction::Uri(uri_act) => {
                    if let Ok(uri) = uri_act.uri() {
                        let trimmed = uri.trim().to_string();
                        if !trimmed.is_empty() {
                            out.push(PageLink {
                                rect,
                                dest: LinkDest::ExternalUrl(trimmed),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

pub fn inspect_open_doc(doc: &PdfDocument<'_>, file_bytes: u64) -> LoadedDocInfo {
    let page_count = doc.pages().len() as usize;
    let page_sizes: Vec<(f32, f32)> = match doc.pages().page_sizes() {
        Ok(rects) => rects
            .into_iter()
            .map(|r| (r.width().value, r.height().value))
            .collect(),
        Err(_) => doc
            .pages()
            .iter()
            .map(|p| (p.width().value, p.height().value))
            .collect(),
    };

    let mut saved_annotations = Vec::new();
    if page_count <= 120 {
        let mut next_id: u64 = 1;
        for page_idx in 0..page_count {
            for (annot_idx, subtype, rect) in inspect_open_doc_page_annotations(doc, page_idx) {
                saved_annotations.push(Annotation {
                    id: next_id,
                    page_index: page_idx,
                    native_annot_index: Some(annot_idx),
                    is_new: false,
                    is_modified: false,
                    is_deleted: false,
                    kind: AnnotationKind::SavedNative { subtype, rect },
                });
                next_id += 1;
            }
        }
    }

    let mut bookmarks = Vec::new();
    let mut bm_id: u64 = 1;
    for bm in doc.bookmarks().iter() {
        let title = bm.title().unwrap_or_default();
        if title.trim().is_empty() {
            continue;
        }
        let page_index = bm
            .destination()
            .and_then(|d| d.page_index().ok())
            .map(|i| i as usize)
            .unwrap_or(0);
        bookmarks.push(BookmarkEntry {
            id: bm_id,
            parent_id: None,
            title,
            page_index,
            depth: 0,
            color: None,
        });
        bm_id += 1;
    }

    let perms = doc.permissions();
    let security = PdfSecurityInfo {
        is_encrypted: perms
            .security_handler_revision()
            .map(|r| !matches!(r, PdfSecurityHandlerRevision::Unprotected))
            .unwrap_or(false),
        can_print: perms.can_print_high_quality().unwrap_or(true),
        can_copy: perms.can_extract_text_and_graphics().unwrap_or(true),
        can_annotate: perms.can_add_or_modify_text_annotations().unwrap_or(true),
        can_modify: perms.can_assemble_document().unwrap_or(true),
        page_count: page_sizes.len(),
        file_bytes,
    };

    LoadedDocInfo {
        page_sizes,
        bookmarks,
        security,
        saved_annotations,
    }
}

#[cfg(test)]
pub fn inspect_pdf(pdfium: &Pdfium, path: &Path, password: Option<&str>) -> InspectResult {
    let file_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    match pdfium.load_pdf_from_file(path, password) {
        Ok(doc) => InspectResult::Loaded(inspect_open_doc(&doc, file_bytes)),
        Err(PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) => {
            InspectResult::PasswordRequired
        }
        Err(e) => InspectResult::Error(format!("Failed to open PDF: {e}")),
    }
}

/// Computes normalized `[u0, v0, u1, v1]` content crop box for Smart Margin Auto-Crop (#8).
/// Detects uniform page border margins (white OR uniform dark slides) and returns a safe crop box
/// with comfortable breathing margin (`~2.2%`), or `None` if margins are already narrow/full-bleed.
pub fn compute_content_crop_box(rgba: &[u8], width: usize, height: usize) -> Option<[f32; 4]> {
    if width < 64 || height < 64 || rgba.len() < width * height * 4 {
        return None;
    }

    // Sample corner background color (average of 4 corners inset by 4px)
    let sample = |x: usize, y: usize| -> (i32, i32, i32) {
        let off = (y * width + x) * 4;
        (rgba[off] as i32, rgba[off + 1] as i32, rgba[off + 2] as i32)
    };
    let c0 = sample(4, 4);
    let c1 = sample(width - 5, 4);
    let c2 = sample(4, height - 5);
    let c3 = sample(width - 5, height - 5);
    let bg_r = (c0.0 + c1.0 + c2.0 + c3.0) / 4;
    let bg_g = (c0.1 + c1.1 + c2.1 + c3.1) / 4;
    let bg_b = (c0.2 + c1.2 + c2.2 + c3.2) / 4;

    // Verify corners are relatively uniform (otherwise it's a full-bleed photo/cover!)
    let corner_diff = [c0, c1, c2, c3]
        .iter()
        .map(|c| (c.0 - bg_r).abs() + (c.1 - bg_g).abs() + (c.2 - bg_b).abs())
        .max()
        .unwrap_or(999);
    if corner_diff > 75 {
        return None;
    }

    let step = (width / 220).clamp(2, 6);
    let mut min_x = width;
    let mut max_x = 0usize;
    let mut min_y = height;
    let mut max_y = 0usize;

    let mut y = 2usize;
    while y + 2 < height {
        let mut x = 2usize;
        while x + 2 < width {
            let off = (y * width + x) * 4;
            let diff = (rgba[off] as i32 - bg_r).abs()
                + (rgba[off + 1] as i32 - bg_g).abs()
                + (rgba[off + 2] as i32 - bg_b).abs();
            if diff > 42 {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
            x += step;
        }
        y += step;
    }

    if min_x >= max_x || min_y >= max_y {
        return None;
    }

    let pad_x = (width as f32 * 0.022).max(8.0);
    let pad_y = (height as f32 * 0.020).max(8.0);
    let u0 = ((min_x as f32 - pad_x) / width as f32).clamp(0.0, 0.30);
    let v0 = ((min_y as f32 - pad_y) / height as f32).clamp(0.0, 0.30);
    let u1 = ((max_x as f32 + pad_x) / width as f32).clamp(0.70, 1.0);
    let v1 = ((max_y as f32 + pad_y) / height as f32).clamp(0.70, 1.0);

    // Only crop if we meaningfully trim at least 5% of total width or height
    if (u1 - u0) > 0.95 && (v1 - v0) > 0.95 {
        None
    } else {
        Some([u0, v0, u1, v1])
    }
}

/// Renders one page from an already-open `PdfDocument`, returning the rendered bitmap + optional
/// clean content auto-crop box (computed BEFORE Dark/Sepia/Highlight compositing!).
#[allow(clippy::too_many_arguments)]
pub fn render_open_doc_page_with_meta(
    doc: &mut PdfDocument<'_>,
    page_index: usize,
    target_width_px: u32,
    rotation_deg: u16,
    tint_mode: PageTintMode,
    hidden_native_annots: &[usize],
    multiply_highlights: &[MultiplyHighlight],
    compute_crop: bool,
) -> Result<(RenderedBitmap, Option<[f32; 4]>), String> {
    let mut page = doc
        .pages()
        .get(page_index as u16)
        .map_err(|e| format!("Page {page_index} out of range: {e}"))?;

    let page_w = page.width().value;
    let page_h = page.height().value;

    // Temporarily hide erased saved annotations so erasing hides them IMMEDIATELY before Save!
    let mut hidden_restore: Vec<(usize, PdfRect)> = Vec::new();
    for &idx in hidden_native_annots {
        if let Ok(mut annot) = page.annotations_mut().get(idx) {
            if let Ok(orig) = annot.bounds() {
                hidden_restore.push((idx, orig));
                let _ = annot.set_bounds(PdfRect::new(
                    PdfPoints::new(-10000.0),
                    PdfPoints::new(-10000.0),
                    PdfPoints::new(-9999.0),
                    PdfPoints::new(-9999.0),
                ));
            }
        }
    }

    let rot = match rotation_deg % 360 {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    };

    let config = PdfRenderConfig::new()
        .set_target_width(target_width_px.clamp(64, 3400) as i32)
        .rotate(rot, true)
        .render_form_data(true)
        .render_annotations(true);

    let rendered_img = page
        .render_with_config(&config)
        .map(|bitmap| {
            let img = bitmap.as_image().into_rgba8();
            (img.width() as usize, img.height() as usize, img.into_raw())
        })
        .map_err(|e| format!("Render failed: {e}"));

    for (idx, orig) in hidden_restore {
        if let Ok(mut annot) = page.annotations_mut().get(idx) {
            let _ = annot.set_bounds(orig);
        }
    }

    let (width, height, mut rgba) = rendered_img?;

    // Compute margin auto-crop on the raw clean bitmap before visual tinting/highlights
    let crop_box = if compute_crop {
        compute_content_crop_box(&rgba, width, height)
    } else {
        None
    };

    let is_dark_paper = match tint_mode {
        PageTintMode::Light => false,
        PageTintMode::DarkInverted => {
            apply_hue_preserving_dark_inversion(&mut rgba);
            true
        }
        PageTintMode::Sepia { warmth_pct } => {
            apply_sepia_reading_tint(&mut rgba, (warmth_pct as f32 / 100.0).clamp(0.15, 1.0));
            false
        }
    };

    if !multiply_highlights.is_empty() && width > 0 && height > 0 {
        composite_smooth_highlights(
            &mut rgba,
            width,
            height,
            page_w,
            page_h,
            rotation_deg,
            is_dark_paper,
            multiply_highlights,
        );
    }

    Ok((RenderedBitmap { width, height, rgba }, crop_box))
}

/// Backward-compatible helper used by tests & simple callers.
#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub fn render_open_doc_page(
    doc: &mut PdfDocument<'_>,
    page_index: usize,
    target_width_px: u32,
    rotation_deg: u16,
    invert_dark: bool,
    hidden_native_annots: &[usize],
    multiply_highlights: &[MultiplyHighlight],
) -> Result<RenderedBitmap, String> {
    let mode = if invert_dark {
        PageTintMode::DarkInverted
    } else {
        PageTintMode::Light
    };
    render_open_doc_page_with_meta(
        doc,
        page_index,
        target_width_px,
        rotation_deg,
        mode,
        hidden_native_annots,
        multiply_highlights,
        false,
    )
    .map(|(bmp, _)| bmp)
}

#[allow(dead_code)]
pub fn render_pdf_page(
    pdfium: &Pdfium,
    path: &Path,
    page_index: usize,
    target_width_px: u32,
    rotation_deg: u16,
    invert_dark: bool,
) -> Result<RenderedBitmap, String> {
    let mut doc = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|e| format!("Render open failed: {e}"))?;
    render_open_doc_page(&mut doc, page_index, target_width_px, rotation_deg, invert_dark, &[], &[])
}

/// Extracts character bounding boxes for one page so Text Selection, Read Aloud, Text-Snap
/// Highlighting & Underlining hug real text lines cleanly.
pub fn extract_open_doc_char_boxes(doc: &PdfDocument<'_>, page_index: usize) -> Vec<CharBox> {
    let Ok(page) = doc.pages().get(page_index as u16) else {
        return Vec::new();
    };
    let page_h = page.height().value;
    let crop = page
        .boundaries()
        .crop()
        .or_else(|_| page.boundaries().media())
        .map(|b| b.bounds)
        .ok();
    let origin_x = crop.map(|c| c.left().value).unwrap_or(0.0);
    let origin_y = crop.map(|c| c.bottom().value).unwrap_or(0.0);

    let Ok(text) = page.text() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ch_obj in text.chars().iter() {
        let Some(ch) = ch_obj.unicode_char() else {
            continue;
        };
        let bounds = ch_obj
            .loose_bounds()
            .ok()
            .filter(|b| b.width().value > 0.1 && b.height().value > 0.1)
            .or_else(|| ch_obj.tight_bounds().ok());
        if let Some(b) = bounds {
            let mut rect = pdfium_rect_to_top_left(b, page_h + origin_y);
            rect.x = (rect.x - origin_x).max(0.0);
            out.push(CharBox { rect, ch });
        }
    }
    out
}

pub fn search_open_doc_pages(
    doc: &PdfDocument<'_>,
    query: &str,
    candidate_pages: &[usize],
) -> Vec<SearchHit> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let pages_to_scan: Vec<usize> = if candidate_pages.is_empty() {
        (0..doc.pages().len() as usize).collect()
    } else {
        candidate_pages.to_vec()
    };

    let mut hits = Vec::new();
    let opts = PdfSearchOptions::new();

    for page_idx in pages_to_scan {
        let Ok(page) = doc.pages().get(page_idx as u16) else {
            continue;
        };
        let page_h = page.height().value;
        let Ok(text_obj) = page.text() else {
            continue;
        };
        let Ok(search) = text_obj.search(q, &opts) else {
            continue;
        };
        let full_text = text_obj.all();
        for segments in search.iter(PdfSearchDirection::SearchForward) {
            let mut rects = Vec::new();
            for seg in segments.iter() {
                rects.push(pdfium_rect_to_top_left(seg.bounds(), page_h));
            }
            if !rects.is_empty() {
                hits.push(SearchHit {
                    page_index: page_idx,
                    snippet: extract_snippet(&full_text, q),
                    rects,
                });
            }
        }
    }
    hits
}

#[cfg(test)]
pub fn search_pdf_pages(
    pdfium: &Pdfium,
    path: &Path,
    query: &str,
    candidate_pages: &[usize],
) -> Result<Vec<SearchHit>, String> {
    let doc = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|e| format!("Search open failed: {e}"))?;
    Ok(search_open_doc_pages(&doc, query, candidate_pages))
}

/// Executes Page Organizer edits directly & atomically on the live PDF file (#3)!
pub fn reorganize_pdf_pages(
    pdfium: &Pdfium,
    source_path: &Path,
    password: Option<&str>,
    op: &PageOrganizerOp,
) -> Result<usize, String> {
    let tmp_path = source_path.with_extension("org.pdf.tmp");
    let new_focus_page: usize;

    match op {
        PageOrganizerOp::MovePage { from, to } => {
            let src = pdfium
                .load_pdf_from_file(source_path, password)
                .map_err(|e| format!("Could not open PDF for reorder: {e}"))?;
            let count = src.pages().len() as usize;
            if *from >= count || *to >= count || from == to {
                return Ok(*from);
            }
            let mut order: Vec<usize> = (0..count).collect();
            let item = order.remove(*from);
            order.insert(*to, item);

            let mut dst = pdfium
                .create_new_pdf()
                .map_err(|e| format!("Could not create reordered PDF: {e}"))?;
            for (dst_idx, src_idx) in order.into_iter().enumerate() {
                dst.pages_mut()
                    .copy_page_from_document(&src, src_idx as u16, dst_idx as u16)
                    .map_err(|e| format!("Page copy failed at {src_idx}: {e}"))?;
            }
            dst.save_to_file(&tmp_path)
                .map_err(|e| format!("Could not write reordered PDF: {e}"))?;
            new_focus_page = *to;
        }
        PageOrganizerOp::DeletePage { page_index } => {
            let doc = pdfium
                .load_pdf_from_file(source_path, password)
                .map_err(|e| format!("Could not open PDF to delete page: {e}"))?;
            let count = doc.pages().len() as usize;
            if count <= 1 {
                return Err("Cannot delete the only page in a PDF.".into());
            }
            if *page_index >= count {
                return Err("Page index out of range.".into());
            }
            let page = doc
                .pages()
                .get(*page_index as u16)
                .map_err(|e| format!("Page not found: {e}"))?;
            page.delete()
                .map_err(|e| format!("Delete page failed: {e}"))?;
            doc.save_to_file(&tmp_path)
                .map_err(|e| format!("Could not write PDF after delete: {e}"))?;
            new_focus_page = (*page_index).min(count - 2);
        }
        PageOrganizerOp::RotatePageCw { page_index } => {
            let doc = pdfium
                .load_pdf_from_file(source_path, password)
                .map_err(|e| format!("Could not open PDF to rotate page: {e}"))?;
            {
                let mut page = doc
                    .pages()
                    .get(*page_index as u16)
                    .map_err(|e| format!("Page not found: {e}"))?;
                let next_rot = match page.rotation().unwrap_or(PdfPageRenderRotation::None) {
                    PdfPageRenderRotation::None => PdfPageRenderRotation::Degrees90,
                    PdfPageRenderRotation::Degrees90 => PdfPageRenderRotation::Degrees180,
                    PdfPageRenderRotation::Degrees180 => PdfPageRenderRotation::Degrees270,
                    PdfPageRenderRotation::Degrees270 => PdfPageRenderRotation::None,
                };
                page.set_rotation(next_rot);
            }
            doc.save_to_file(&tmp_path)
                .map_err(|e| format!("Could not save rotated page: {e}"))?;
            new_focus_page = *page_index;
        }
        PageOrganizerOp::InsertNotePage { after_index, template } => {
            let mut doc = pdfium
                .load_pdf_from_file(source_path, password)
                .map_err(|e| format!("Could not open PDF to insert note page: {e}"))?;
            let count = doc.pages().len() as usize;
            let insert_at = (*after_index + 1).min(count);
            let (pw, ph) = doc
                .pages()
                .get((*after_index).min(count.saturating_sub(1)) as u16)
                .map(|p| (p.width().value, p.height().value))
                .unwrap_or((595.0, 842.0));

            {
                let mut page = doc
                    .pages_mut()
                    .create_page_at_index(
                        PdfPagePaperSize::Custom(PdfPoints::new(pw), PdfPoints::new(ph)),
                        insert_at as u16,
                    )
                    .map_err(|e| format!("Create note page failed: {e}"))?;

                let line_col = PdfColor::new(212, 222, 236, 255);
                let margin_col = PdfColor::new(240, 178, 178, 255);
                match template {
                    PageNoteTemplate::Blank => {}
                    PageNoteTemplate::Lined => {
                        let step = 24.0_f32;
                        let mut y = 54.0_f32;
                        while y < ph - 48.0 {
                            let _ = page.objects_mut().create_path_object_line(
                                PdfPoints::new(36.0),
                                PdfPoints::new(y),
                                PdfPoints::new(pw - 36.0),
                                PdfPoints::new(y),
                                line_col,
                                PdfPoints::new(0.6),
                            );
                            y += step;
                        }
                        let _ = page.objects_mut().create_path_object_line(
                            PdfPoints::new(64.0),
                            PdfPoints::new(36.0),
                            PdfPoints::new(64.0),
                            PdfPoints::new(ph - 36.0),
                            margin_col,
                            PdfPoints::new(0.8),
                        );
                    }
                    PageNoteTemplate::Grid => {
                        let step = 20.0_f32;
                        let mut y = 36.0_f32;
                        while y <= ph - 36.0 {
                            let _ = page.objects_mut().create_path_object_line(
                                PdfPoints::new(36.0),
                                PdfPoints::new(y),
                                PdfPoints::new(pw - 36.0),
                                PdfPoints::new(y),
                                line_col,
                                PdfPoints::new(0.5),
                            );
                            y += step;
                        }
                        let mut x = 36.0_f32;
                        while x <= pw - 36.0 {
                            let _ = page.objects_mut().create_path_object_line(
                                PdfPoints::new(x),
                                PdfPoints::new(36.0),
                                PdfPoints::new(x),
                                PdfPoints::new(ph - 36.0),
                                line_col,
                                PdfPoints::new(0.5),
                            );
                            x += step;
                        }
                    }
                }
            }
            doc.save_to_file(&tmp_path)
                .map_err(|e| format!("Could not save inserted note page: {e}"))?;
            new_focus_page = insert_at;
        }
        PageOrganizerOp::MergePdf { merge_path, after_index } => {
            let mut doc = pdfium
                .load_pdf_from_file(source_path, password)
                .map_err(|e| format!("Could not open target PDF for merge: {e}"))?;
            let other = pdfium
                .load_pdf_from_file(merge_path, None)
                .map_err(|e| format!("Could not open PDF to merge: {e}"))?;
            let other_len = other.pages().len();
            if other_len == 0 {
                return Err("Selected PDF to merge has 0 pages.".into());
            }
            let count = doc.pages().len() as usize;
            let insert_at = (*after_index + 1).min(count);
            for i in 0..other_len {
                doc.pages_mut()
                    .copy_page_from_document(&other, i, (insert_at + i as usize) as u16)
                    .map_err(|e| format!("Merge copy failed at page {}: {e}", i + 1))?;
            }
            doc.save_to_file(&tmp_path)
                .map_err(|e| format!("Could not save merged PDF: {e}"))?;
            new_focus_page = insert_at;
        }
    }

    std::fs::rename(&tmp_path, source_path)
        .or_else(|_| {
            std::fs::copy(&tmp_path, source_path)?;
            let _ = std::fs::remove_file(&tmp_path);
            Ok::<(), std::io::Error>(())
        })
        .map_err(|e| format!("Could not finalize reorganized PDF: {e}"))?;
    Ok(new_focus_page)
}

/// Permanently deletes erased saved annotations AND bakes ALL new/modified annotations
/// (Highlights, Underlines, Freehand Underlines, Freehand Highlights, Ink, Rich Shapes,
/// Rich FreeText, Sticky Notes, and Pasted Images) as real erasable PDF annotations!
pub fn save_pdf_with_annotations(
    pdfium: &Pdfium,
    source_path: &Path,
    dest_path: &Path,
    password: Option<&str>,
    annotations: &[Annotation],
) -> Result<(), String> {
    let mut doc = pdfium
        .load_pdf_from_file(source_path, password)
        .map_err(|e| format!("Save open failed: {e}"))?;

    let page_count = doc.pages().len() as usize;

    for page_idx in 0..page_count {
        let page_annots: Vec<&Annotation> = annotations
            .iter()
            .filter(|a| a.page_index == page_idx)
            .collect();
        if page_annots.is_empty() {
            continue;
        }

        let mut to_delete_native: Vec<usize> = page_annots
            .iter()
            .filter(|a| a.is_deleted || (a.is_modified && a.native_annot_index.is_some()))
            .filter_map(|a| a.native_annot_index)
            .collect();
        to_delete_native.sort_unstable();
        to_delete_native.dedup();
        to_delete_native.reverse();

        let mut page = doc
            .pages()
            .get(page_idx as u16)
            .map_err(|e| format!("Page {page_idx}: {e}"))?;
        let page_h = page.height().value;

        for native_idx in to_delete_native {
            if let Ok(annot) = page.annotations().get(native_idx) {
                let _ = page.annotations_mut().delete_annotation(annot);
            }
        }

        let helvetica = doc.fonts_mut().helvetica();
        let helvetica_bold = doc.fonts_mut().helvetica_bold();
        let helvetica_oblique = doc.fonts_mut().helvetica_oblique();
        let times = doc.fonts_mut().times_roman();
        let courier = doc.fonts_mut().courier();

        for annot in page_annots.iter().filter(|a| !a.is_deleted && (a.is_new || a.is_modified)) {
            match &annot.kind {
                AnnotationKind::Highlight { quads, color, .. } => {
                    if quads.is_empty() {
                        continue;
                    }
                    if let Ok(mut hl) = page.annotations_mut().create_highlight_annotation() {
                        let union = annot.bounds();
                        let _ = hl.set_bounds(top_left_to_pdfium_rect(union, page_h));
                        let _ = hl.set_fill_color(PdfColor::new(color.r, color.g, color.b, color.a));
                        let _ = hl.set_stroke_color(PdfColor::new(color.r, color.g, color.b, color.a));
                        for q in quads {
                            let qr = top_left_to_pdfium_rect(*q, page_h);
                            let _ = hl
                                .attachment_points_mut()
                                .create_attachment_point_at_end(PdfQuadPoints::from_rect(&qr));
                        }
                    }
                }
                AnnotationKind::Underline {
                    quads,
                    color,
                    thickness,
                    ..
                } => {
                    if quads.is_empty() {
                        continue;
                    }
                    if let Ok(mut stamp) = page.annotations_mut().create_stamp_annotation() {
                        let b = annot.bounds();
                        let pad = (*thickness + 4.0).max(4.0);
                        let _ = stamp.set_bounds(top_left_to_pdfium_rect(
                            AppRect::new(b.x - pad, b.y - pad, b.w + pad * 2.0, b.h + pad * 2.0),
                            page_h,
                        ));
                        let pdf_col = PdfColor::new(color.r, color.g, color.b, color.a);
                        for q in quads {
                            let y_line = page_h - (q.y + q.h - 0.8);
                            let _ = stamp.objects_mut().create_path_object_line(
                                PdfPoints::new(q.x),
                                PdfPoints::new(y_line),
                                PdfPoints::new(q.x + q.w),
                                PdfPoints::new(y_line),
                                pdf_col,
                                PdfPoints::new(*thickness),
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
                        if let Ok(mut ink) = page.annotations_mut().create_ink_annotation() {
                            let b = annot.bounds();
                            let pad = (*thickness + 4.0).max(4.0);
                            let _ = ink.set_bounds(top_left_to_pdfium_rect(
                                AppRect::new(b.x - pad, b.y - pad, b.w + pad * 2.0, b.h + pad * 2.0),
                                page_h,
                            ));
                            let pdf_col = PdfColor::new(color.r, color.g, color.b, color.a);
                            let _ = ink.set_stroke_color(pdf_col);
                            for w in points.windows(2) {
                                let _ = ink.objects_mut().create_path_object_line(
                                    PdfPoints::new(w[0].x),
                                    PdfPoints::new(page_h - w[0].y),
                                    PdfPoints::new(w[1].x),
                                    PdfPoints::new(page_h - w[1].y),
                                    pdf_col,
                                    PdfPoints::new(*thickness),
                                );
                            }
                        }
                    }
                }
                AnnotationKind::FreehandHighlight { points, color, width } => {
                    if points.len() >= 2 {
                        if let Ok(mut stamp) = page.annotations_mut().create_stamp_annotation() {
                            let _ = stamp.set_bounds(top_left_to_pdfium_rect(annot.bounds(), page_h));
                            let pdf_col = PdfColor::new(color.r, color.g, color.b, (color.a as u16 * 65 / 100) as u8);
                            for w in points.windows(2) {
                                let _ = stamp.objects_mut().create_path_object_line(
                                    PdfPoints::new(w[0].x),
                                    PdfPoints::new(page_h - w[0].y),
                                    PdfPoints::new(w[1].x),
                                    PdfPoints::new(page_h - w[1].y),
                                    pdf_col,
                                    PdfPoints::new(*width),
                                );
                            }
                        }
                    }
                }
                AnnotationKind::Ink {
                    points,
                    pressures,
                    color,
                    width,
                } => {
                    if points.len() >= 2 {
                        if let Ok(mut ink) = page.annotations_mut().create_ink_annotation() {
                            let b = annot.bounds();
                            let pad = (*width * 1.6).max(4.0);
                            let padded = AppRect::new(b.x - pad, b.y - pad, b.w + pad * 2.0, b.h + pad * 2.0);
                            let _ = ink.set_bounds(top_left_to_pdfium_rect(padded, page_h));
                            let pdf_col = PdfColor::new(color.r, color.g, color.b, color.a);
                            let _ = ink.set_stroke_color(pdf_col);
                            for (i, w) in points.windows(2).enumerate() {
                                let p0 = pressures.get(i).copied().unwrap_or(0.65);
                                let p1 = pressures.get(i + 1).copied().unwrap_or(p0);
                                let p_mid = ((p0 + p1) * 0.5).clamp(0.05, 1.0);
                                let seg_w = (*width * (0.38 + 0.96 * p_mid)).max(0.6);
                                let _ = ink.objects_mut().create_path_object_line(
                                    PdfPoints::new(w[0].x),
                                    PdfPoints::new(page_h - w[0].y),
                                    PdfPoints::new(w[1].x),
                                    PdfPoints::new(page_h - w[1].y),
                                    pdf_col,
                                    PdfPoints::new(seg_w),
                                );
                            }
                        }
                    }
                }
                AnnotationKind::Shape {
                    kind,
                    start,
                    end,
                    stroke,
                    width,
                    fill,
                    opacity,
                    ..
                } => {
                    if let Ok(mut stamp) = page.annotations_mut().create_stamp_annotation() {
                        let b = annot.bounds();
                        let pad = 16.0;
                        let padded = AppRect::new(b.x - pad, b.y - pad, b.w + pad * 2.0, b.h + pad * 2.0);
                        let _ = stamp.set_bounds(top_left_to_pdfium_rect(padded, page_h));
                        let alpha = ((stroke.a as f32) * opacity.clamp(0.15, 1.0)).round() as u8;
                        let pdf_color = PdfColor::new(stroke.r, stroke.g, stroke.b, alpha);
                        let pdf_fill = fill.map(|fc| {
                            let fa = ((fc.a as f32) * opacity.clamp(0.15, 1.0)).round() as u8;
                            PdfColor::new(fc.r, fc.g, fc.b, fa)
                        });
                        let stroke_w = PdfPoints::new(*width);
                        match kind {
                            ShapeKind::Rectangle => {
                                let pdf_rect = top_left_to_pdfium_rect(AppRect::from_points(*start, *end), page_h);
                                let _ = stamp.objects_mut().create_path_object_rect(
                                    pdf_rect,
                                    Some(pdf_color),
                                    Some(stroke_w),
                                    pdf_fill,
                                );
                            }
                            ShapeKind::Ellipse => {
                                let pdf_rect = top_left_to_pdfium_rect(AppRect::from_points(*start, *end), page_h);
                                let _ = stamp.objects_mut().create_path_object_ellipse(
                                    pdf_rect,
                                    Some(pdf_color),
                                    Some(stroke_w),
                                    pdf_fill,
                                );
                            }
                            ShapeKind::Arrow => {
                                let (lw, rw) = arrow_wings(*start, *end, 14.0);
                                let _ = stamp.objects_mut().create_path_object_line(
                                    PdfPoints::new(start.x),
                                    PdfPoints::new(page_h - start.y),
                                    PdfPoints::new(end.x),
                                    PdfPoints::new(page_h - end.y),
                                    pdf_color,
                                    stroke_w,
                                );
                                let _ = stamp.objects_mut().create_path_object_line(
                                    PdfPoints::new(end.x),
                                    PdfPoints::new(page_h - end.y),
                                    PdfPoints::new(lw.x),
                                    PdfPoints::new(page_h - lw.y),
                                    pdf_color,
                                    stroke_w,
                                );
                                let _ = stamp.objects_mut().create_path_object_line(
                                    PdfPoints::new(end.x),
                                    PdfPoints::new(page_h - end.y),
                                    PdfPoints::new(rw.x),
                                    PdfPoints::new(page_h - rw.y),
                                    pdf_color,
                                    stroke_w,
                                );
                            }
                        }
                    }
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
                    if !text.trim().is_empty() {
                        if let Ok(mut stamp) = page.annotations_mut().create_stamp_annotation() {
                            let _ = stamp.set_bounds(top_left_to_pdfium_rect(*rect, page_h));
                            if let Some(bg) = bg_color {
                                let pdf_rect = top_left_to_pdfium_rect(*rect, page_h);
                                let _ = stamp.objects_mut().create_path_object_rect(
                                    pdf_rect,
                                    None,
                                    None,
                                    Some(PdfColor::new(bg.r, bg.g, bg.b, bg.a)),
                                );
                            }
                            let font = match font_family {
                                TextFontFamily::Serif => times,
                                TextFontFamily::Mono => courier,
                                TextFontFamily::Sans => {
                                    if *bold {
                                        helvetica_bold
                                    } else if *italic {
                                        helvetica_oblique
                                    } else {
                                        helvetica
                                    }
                                }
                            };
                            let mut y_cursor = page_h - rect.y - *font_size;
                            for line in text.lines() {
                                if let Ok(mut obj) = stamp.objects_mut().create_text_object(
                                    PdfPoints::new(rect.x + 2.0),
                                    PdfPoints::new(y_cursor),
                                    line,
                                    font,
                                    PdfPoints::new(*font_size),
                                ) {
                                    let _ = obj.set_fill_color(PdfColor::new(color.r, color.g, color.b, color.a));
                                }
                                y_cursor -= *font_size * 1.25;
                            }
                        }
                    }
                }
                AnnotationKind::StickyNote { pos, text, color } => {
                    if let Ok(mut note) = page.annotations_mut().create_text_annotation(text) {
                        let pdf_rect = top_left_to_pdfium_rect(AppRect::new(pos.x, pos.y, 24.0, 24.0), page_h);
                        let _ = note.set_bounds(pdf_rect);
                        let _ = note.set_fill_color(PdfColor::new(color.r, color.g, color.b, color.a));
                    }
                }
                AnnotationKind::ImageStamp { rect, png_bytes, .. } => {
                    if let Ok(dyn_img) = image::load_from_memory(png_bytes) {
                        if let Ok(mut stamp) = page.annotations_mut().create_stamp_annotation() {
                            let _ = stamp.set_bounds(top_left_to_pdfium_rect(*rect, page_h));
                            let _ = stamp.objects_mut().create_image_object(
                                PdfPoints::new(rect.x),
                                PdfPoints::new(page_h - rect.y - rect.h),
                                &dyn_img,
                                Some(PdfPoints::new(rect.w)),
                                Some(PdfPoints::new(rect.h)),
                            );
                        }
                    }
                }
                AnnotationKind::SavedNative { .. } => {}
            }
        }
    }

    let tmp_path = dest_path.with_extension("pdf.tmp");
    doc.save_to_file(&tmp_path)
        .map_err(|e| format!("PDFium save failed: {e}"))?;
    drop(doc);
    std::fs::rename(&tmp_path, dest_path)
        .or_else(|_| {
            std::fs::copy(&tmp_path, dest_path)?;
            let _ = std::fs::remove_file(&tmp_path);
            Ok::<(), std::io::Error>(())
        })
        .map_err(|e| format!("Could not finalize saved PDF: {e}"))?;
    Ok(())
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let dx = (px - cx).abs() - (hx - r);
    let dy = (py - cy).abs() - (hy - r);
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

#[inline]
fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq < 1e-4 {
        0.0
    } else {
        (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0)
    };
    let cx = ax + abx * t;
    let cy = ay + aby * t;
    ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt()
}

#[inline]
fn smooth_aa(sd: f32, feather: f32) -> f32 {
    let t = ((feather - sd) / (feather * 2.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Single-pass SDF rounded-pill & smooth-capsule highlight compositor!
/// Supports ALL pastel/vivid colors PLUS Black (`#1C1E24`) cleanly on Light, Sepia, AND Dark paper
/// with zero double-darkening overlap mud!
#[allow(clippy::too_many_arguments)]
fn composite_smooth_highlights(
    rgba: &mut [u8],
    width: usize,
    height: usize,
    page_w: f32,
    page_h: f32,
    rotation_deg: u16,
    invert_dark: bool,
    highlights: &[MultiplyHighlight],
) {
    let (disp_w, disp_h) = if rotation_deg % 180 == 90 {
        (page_h, page_w)
    } else {
        (page_w, page_h)
    };
    let sx = width as f32 / disp_w.max(1.0);
    let sy = height as f32 / disp_h.max(1.0);
    let s_avg = (sx + sy) * 0.5;

    struct PxQuad {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgba,
    }
    struct PxStroke {
        pts: Vec<(f32, f32)>,
        half_w: f32,
        color: Rgba,
    }

    let mut px_quads: Vec<PxQuad> = Vec::new();
    let mut px_strokes: Vec<PxStroke> = Vec::new();
    let mut bb_min_x = width as f32;
    let mut bb_min_y = height as f32;
    let mut bb_max_x = 0.0_f32;
    let mut bb_max_y = 0.0_f32;

    for hl in highlights {
        for q in &hl.quads {
            let (ax, ay) = rotate_pt_fwd(q.x, q.y, page_w, page_h, rotation_deg);
            let (bx, by) = rotate_pt_fwd(q.x + q.w, q.y + q.h, page_w, page_h, rotation_deg);
            let x0 = ax.min(bx) * sx;
            let x1 = ax.max(bx) * sx;
            let y0 = ay.min(by) * sy;
            let y1 = ay.max(by) * sy;
            if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
                continue;
            }
            bb_min_x = bb_min_x.min(x0 - 3.0);
            bb_min_y = bb_min_y.min(y0 - 3.0);
            bb_max_x = bb_max_x.max(x1 + 3.0);
            bb_max_y = bb_max_y.max(y1 + 3.0);
            px_quads.push(PxQuad {
                x0,
                y0,
                x1,
                y1,
                color: hl.color,
            });
        }
        if hl.freehand_points.len() >= 2 {
            let half_w = (hl.freehand_width * 0.5 * s_avg).clamp(3.0, 48.0);
            let mut pts = Vec::with_capacity(hl.freehand_points.len());
            for pt in &hl.freehand_points {
                let (rx, ry) = rotate_pt_fwd(pt.x, pt.y, page_w, page_h, rotation_deg);
                let px = rx * sx;
                let py = ry * sy;
                bb_min_x = bb_min_x.min(px - half_w - 3.0);
                bb_min_y = bb_min_y.min(py - half_w - 3.0);
                bb_max_x = bb_max_x.max(px + half_w + 3.0);
                bb_max_y = bb_max_y.max(py + half_w + 3.0);
                pts.push((px, py));
            }
            px_strokes.push(PxStroke {
                pts,
                half_w,
                color: hl.color,
            });
        }
    }

    if px_quads.is_empty() && px_strokes.is_empty() {
        return;
    }

    let bx0 = bb_min_x.floor().clamp(0.0, (width.saturating_sub(1)) as f32) as usize;
    let by0 = bb_min_y.floor().clamp(0.0, (height.saturating_sub(1)) as f32) as usize;
    let bx1 = bb_max_x.ceil().clamp(0.0, width as f32) as usize;
    let by1 = bb_max_y.ceil().clamp(0.0, height as f32) as usize;
    let bw = bx1.saturating_sub(bx0);
    let bh = by1.saturating_sub(by0);
    if bw == 0 || bh == 0 {
        return;
    }

    let cells = bw * bh;
    let mut cov_buf = vec![0.0_f32; cells];
    let mut col_buf = vec![[0u8; 4]; cells];

    for q in &px_quads {
        let qx0 = ((q.x0 - 2.0).floor().max(bx0 as f32) as usize).min(bx1);
        let qy0 = ((q.y0 - 2.0).floor().max(by0 as f32) as usize).min(by1);
        let qx1 = ((q.x1 + 2.0).ceil().min(bx1 as f32) as usize).max(qx0);
        let qy1 = ((q.y1 + 2.0).ceil().min(by1 as f32) as usize).max(qy0);

        let cx = (q.x0 + q.x1) * 0.5;
        let cy = (q.y0 + q.y1) * 0.5;
        let hx = (q.x1 - q.x0) * 0.5;
        let hy = (q.y1 - q.y0) * 0.5;
        let radius = (hx.min(hy) * 0.68).clamp(2.5, 9.0);

        for y in qy0..qy1 {
            let py = y as f32 + 0.5;
            let row_off = (y - by0) * bw;
            for x in qx0..qx1 {
                let px = x as f32 + 0.5;
                let sd = sd_rounded_box(px, py, cx, cy, hx, hy, radius);
                if sd >= 1.2 {
                    continue;
                }
                let a = smooth_aa(sd, 1.15);
                if a <= 0.005 {
                    continue;
                }
                let idx = row_off + (x - bx0);
                if a > cov_buf[idx] {
                    cov_buf[idx] = a;
                    col_buf[idx] = [q.color.r, q.color.g, q.color.b, q.color.a];
                }
            }
        }
    }

    for st in &px_strokes {
        let pad = st.half_w + 2.0;
        for seg in st.pts.windows(2) {
            let (ax, ay) = seg[0];
            let (bx, by) = seg[1];
            let sx0 = ((ax.min(bx) - pad).floor().max(bx0 as f32) as usize).min(bx1);
            let sy0 = ((ay.min(by) - pad).floor().max(by0 as f32) as usize).min(by1);
            let sx1 = ((ax.max(bx) + pad).ceil().min(bx1 as f32) as usize).max(sx0);
            let sy1 = ((ay.max(by) + pad).ceil().min(by1 as f32) as usize).max(sy0);

            for y in sy0..sy1 {
                let py = y as f32 + 0.5;
                let row_off = (y - by0) * bw;
                for x in sx0..sx1 {
                    let px = x as f32 + 0.5;
                    let sd = dist_to_segment(px, py, ax, ay, bx, by) - st.half_w;
                    if sd >= 1.3 {
                        continue;
                    }
                    let a = smooth_aa(sd, 1.25);
                    if a <= 0.005 {
                        continue;
                    }
                    let idx = row_off + (x - bx0);
                    if a > cov_buf[idx] {
                        cov_buf[idx] = a;
                        col_buf[idx] = [st.color.r, st.color.g, st.color.b, st.color.a];
                    }
                }
            }
        }
    }

    for y in by0..by1 {
        let row_buf = (y - by0) * bw;
        let row_img = y * width;
        for x in bx0..bx1 {
            let b_idx = row_buf + (x - bx0);
            let cov = cov_buf[b_idx];
            if cov <= 0.005 {
                continue;
            }
            let c = col_buf[b_idx];
            let p_idx = (row_img + x) * 4;
            if p_idx + 2 >= rgba.len() {
                continue;
            }

            let is_black_hl = c[0] < 55 && c[1] < 55 && c[2] < 60;

            if !invert_dark {
                if is_black_hl {
                    // Black marker/highlighter: smooth dark charcoal ink blend (legible dark shade or blackout)
                    let strength = (c[3] as f32 / 255.0).clamp(0.42, 0.85) * cov;
                    let dr = rgba[p_idx] as f32;
                    let dg = rgba[p_idx + 1] as f32;
                    let db = rgba[p_idx + 2] as f32;
                    rgba[p_idx] = (dr * (1.0 - strength) + c[0] as f32 * strength).round() as u8;
                    rgba[p_idx + 1] = (dg * (1.0 - strength) + c[1] as f32 * strength).round() as u8;
                    rgba[p_idx + 2] = (db * (1.0 - strength) + c[2] as f32 * strength).round() as u8;
                } else {
                    // Light / Sepia paper: true luminous pastel multiply (black ink stays pitch-black!)
                    let strength = (c[3] as f32 / 255.0).clamp(0.25, 0.72) * cov;
                    let tr = 1.0 - strength * (1.0 - c[0] as f32 / 255.0);
                    let tg = 1.0 - strength * (1.0 - c[1] as f32 / 255.0);
                    let tb = 1.0 - strength * (1.0 - c[2] as f32 / 255.0);
                    rgba[p_idx] = ((rgba[p_idx] as f32) * tr).round().clamp(0.0, 255.0) as u8;
                    rgba[p_idx + 1] = ((rgba[p_idx + 1] as f32) * tg).round().clamp(0.0, 255.0) as u8;
                    rgba[p_idx + 2] = ((rgba[p_idx + 2] as f32) * tb).round().clamp(0.0, 255.0) as u8;
                }
            } else if is_black_hl {
                // Dark paper + Black highlighter: sleek graphite-slate pill so it stands out cleanly on charcoal!
                let alpha = 0.65 * cov;
                let dr = rgba[p_idx] as f32;
                let dg = rgba[p_idx + 1] as f32;
                let db = rgba[p_idx + 2] as f32;
                rgba[p_idx] = (dr * (1.0 - alpha) + 12.0 * alpha).round() as u8;
                rgba[p_idx + 1] = (dg * (1.0 - alpha) + 14.0 * alpha).round() as u8;
                rgba[p_idx + 2] = (db * (1.0 - alpha) + 18.0 * alpha).round() as u8;
            } else {
                // Dark paper: rich luminous highlighter glow keeping white letters razor-crisp!
                let dr = rgba[p_idx] as f32 / 255.0;
                let dg = rgba[p_idx + 1] as f32 / 255.0;
                let db = rgba[p_idx + 2] as f32 / 255.0;
                let lum = 0.299 * dr + 0.587 * dg + 0.114 * db;
                let alpha = (0.36 * (1.0 - lum * 0.48)).clamp(0.15, 0.38) * cov;
                let hr = c[0] as f32 / 255.0;
                let hg = c[1] as f32 / 255.0;
                let hb = c[2] as f32 / 255.0;
                rgba[p_idx] = ((dr * (1.0 - alpha) + hr * alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[p_idx + 1] = ((dg * (1.0 - alpha) + hg * alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba[p_idx + 2] = ((db * (1.0 - alpha) + hb * alpha).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

/// Warm parchment eye-care paper tint (`warmth` in `0.15..=1.0`) for comfortable long study sessions (#9)!
pub fn apply_sepia_reading_tint(rgba: &mut [u8], warmth: f32) {
    let w = warmth.clamp(0.15, 1.0);
    // Warm paper tint multipliers: pure white (255,255,255) -> warm cream (~246, 236, 214 at w=0.65)
    let mr = 1.0 - 0.045 * w;
    let mg = 1.0 - 0.105 * w;
    let mb = 1.0 - 0.220 * w;
    for px in rgba.chunks_exact_mut(4) {
        px[0] = ((px[0] as f32) * mr).round().clamp(0.0, 255.0) as u8;
        px[1] = ((px[1] as f32) * mg).round().clamp(0.0, 255.0) as u8;
        px[2] = ((px[2] as f32) * mb).round().clamp(0.0, 255.0) as u8;
    }
}

/// Hue-preserving luminance inversion for comfortable Windows 11 Dark Mode reading.
pub fn apply_hue_preserving_dark_inversion(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let r = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let b = px[2] as f32 / 255.0;

        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let lum = 0.5 * (max_c + min_c);
        let target_lum = 0.11 + (1.0 - lum) * 0.79;
        let delta = target_lum - lum;

        px[0] = ((r + delta).clamp(0.0, 1.0) * 255.0) as u8;
        px[1] = ((g + delta).clamp(0.0, 1.0) * 255.0) as u8;
        px[2] = ((b + delta).clamp(0.0, 1.0) * 255.0) as u8;
    }
}

fn pdfium_rect_to_top_left(r: PdfRect, page_h: f32) -> AppRect {
    let x = r.left().value;
    let y = (page_h - r.top().value).max(0.0);
    let w = (r.right().value - r.left().value).abs().max(2.0);
    let h = (r.top().value - r.bottom().value).abs().max(2.0);
    AppRect::new(x, y, w, h)
}

fn top_left_to_pdfium_rect(r: AppRect, page_h: f32) -> PdfRect {
    let bottom = page_h - (r.y + r.h);
    let top = page_h - r.y;
    PdfRect::new(
        PdfPoints::new(bottom),
        PdfPoints::new(r.x),
        PdfPoints::new(top),
        PdfPoints::new(r.x + r.w),
    )
}

fn extract_snippet(full: &str, query: &str) -> String {
    let lower = full.to_lowercase();
    let q = query.to_lowercase();
    if let Some(pos) = lower.find(&q) {
        let start = full.floor_char_boundary(pos.saturating_sub(28));
        let end = full.ceil_char_boundary((pos + q.len() + 36).min(full.len()));
        return full[start..end].replace('\n', " ").trim().to_string();
    }
    full.chars().take(60).collect::<String>().replace('\n', " ")
}

/// Generates a clean, spec-valid multi-page Welcome Guide PDF.
pub fn write_welcome_guide_pdf(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let pages = [
        "Rust PDF Reader v2.0 for Windows 11\n\nWelcome! Native Windows 11 Fluent PDF Reader powered by Chromium PDFium\nwith hardware-adaptive pre-rendering, XP-Pen stylus ink, enhanced OCR & Underlining.\n\nFloating Quick-Annotation Bar (customizable keys 1-9):\n  1 = Select / Copy / Pan     |   Click any active tool for 10+ Colors & Custom Picker!\n  2 = Highlighter (Text-Snap) |   3 = Underline (Text-Snap & Freehand — sticks to text!)\n  4 = Blue Pen (XP-Pen)       |   5 = Black Pen (Pressure Curve & Stabilizer)\n  6 = Eraser                  |   7 = Rectangle   |   8 = Arrow   |   9 = Rich Write on PDF",
        "Chapter 2: Enhanced OCR, Reading Comfort & Split-Screen\n\nRust PDF Reader automatically detects scanned/dark-slide pages and runs\ncontrast-enhanced Windows 11 Neural OCR so Text Selection, Copy, Highlight, Underline,\nand Read Aloud work reliably across virtually any PDF!\n\nTry Two-Page Spread, Split-Screen Compare, Smart Margin Auto-Crop,\nWarm Sepia Eye-Care Theme, Notes Summary Export, and Home Virtual Folders!",
        "Chapter 3: XP-Pen Stylus, Page Organizer & Windows Print\n\n- Press Q (or XP-Pen barrel button) for the Radial Quick-Wheel right at your pen tip.\n- Use Alt+Left / Alt+Right to navigate link & TOC jump history.\n- Press Ctrl+D to add color-tagged page bookmarks; Ctrl+P for native Windows Print.\n- Open Pages in the sidebar to reorder, rotate, delete, insert Lined/Grid note pages, or merge PDFs.\n- Right-click any tab to pop it out into a second window for dual-monitor studying!",
    ];

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();

    offsets.push(out.len());
    out.push_str("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    offsets.push(out.len());
    out.push_str("2 0 obj\n<< /Type /Pages /Kids [");
    for i in 0..pages.len() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{} 0 R", 4 + i * 2));
    }
    out.push_str(&format!("] /Count {} >>\nendobj\n", pages.len()));

    offsets.push(out.len());
    out.push_str("3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n");

    for (i, text) in pages.iter().enumerate() {
        let page_obj = 4 + i * 2;
        let content_obj = 5 + i * 2;
        let mut stream = String::from("BT\n/F1 13 Tf\n54 730 Td\n20 TL\n");
        for line in text.lines() {
            let esc = line.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
            stream.push_str(&format!("({esc}) Tj T*\n"));
        }
        stream.push_str("ET");

        offsets.push(out.len());
        out.push_str(&format!(
            "{page_obj} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_obj} 0 R >>\nendobj\n"
        ));

        offsets.push(out.len());
        out.push_str(&format!(
            "{content_obj} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
            stream.len()
        ));
    }

    let xref = out.len();
    let total = offsets.len() + 1;
    out.push_str(&format!("xref\n0 {total}\n0000000000 65535 f \n"));
    for off in offsets {
        out.push_str(&format!("{off:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {total} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));

    std::fs::write(path, out.as_bytes()).map_err(|e| format!("Could not write Welcome Guide PDF: {e}"))
}
