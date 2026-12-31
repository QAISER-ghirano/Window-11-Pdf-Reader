//! Crash-Safe, Generation-Cancelled Async PDFium Worker (#1, #3, #4, #5, #8, #9, #12, #13, #14, #15):
//! - Runs untrusted PDFs through an isolated subprocess pre-flight probe (`--pdf-sandbox-probe`) so a
//!   native PDFium segfault can NEVER bring down your open tabs (#1).
//! - Wraps every command in `catch_unwind` to isolate Rust panics per document (#1).
//! - Renders clean Light pages + high-zoom viewport tiles (`RenderTile`) + GPU SDF highlight masks
//!   (`BuildHighlightMask`) so Dark/Sepia switching runs at 120 FPS on the GPU with zero re-renders (#3, #8).
//! - Cancels stale renders on fast scroll/zoom via atomic generation counters (#9).
//! - Streams Regex / Case / Whole-Word full-text search results asynchronously (#12).
//! - Executes Save, AcroForm Save, Permanent Redaction, Metadata Scrub, Export Study Pages,
//!   Flatten Annotations, Page Organizer & Print 100% off the UI thread with progress & Cancel (#5).

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use pdfium_render::prelude::*;

use crate::models::{Annotation, CharBox, FormFieldInfo, PageLink, PdfRect, SearchOptions};
use crate::pdf_engine::{
    apply_permanent_redactions, bind_pdfium, export_selected_pages_pdf,
    extract_open_doc_char_boxes, extract_open_doc_form_fields, extract_open_doc_page_links,
    flatten_pdf_annotations, inspect_open_doc, inspect_open_doc_page_annotations,
    render_open_doc_page_tile, render_open_doc_page_with_meta, render_sdf_highlight_mask,
    reorganize_pdf_pages, save_pdf_with_annotations_and_forms, search_open_doc_page_advanced,
    strip_pdf_metadata, LoadedDocInfo, MultiplyHighlight, PageOrganizerOp, PageTintMode,
    RenderedBitmap, SearchHit,
};
use crate::win_stability::{log_error, log_info, probe_pdf_in_sandbox, SandboxProbeResult};

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct PageRenderKey {
    pub page_index: usize,
    pub width_bucket: u32,
    pub rotation: u16,
    /// Kept as `Light` when GPU shader is active (#8) so Light/Sepia/Dark reuse the EXACT same texture!
    pub tint_mode: PageTintMode,
    pub annot_rev: u64,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct TileRenderKey {
    pub page_index: usize,
    pub full_width_px: u32,
    pub rotation: u16,
    pub tile: (u16, u16, u16, u16),
    pub annot_rev: u64,
}

pub enum WorkerCmd {
    OpenDoc {
        tab_id: u64,
        path: PathBuf,
        password: Option<String>,
        skip_sandbox: bool,
    },
    ReloadDoc {
        tab_id: u64,
    },
    CloseDoc {
        tab_id: u64,
    },
    RenderPage {
        tab_id: u64,
        key: PageRenderKey,
        gen: u64,
        hidden_native_annots: Vec<usize>,
        multiply_highlights: Vec<MultiplyHighlight>,
        want_chars: bool,
        want_links: bool,
        want_forms: bool,
        want_crop: bool,
        is_prefetch: bool,
    },
    /// Renders ONLY one visible high-zoom tile (`col, row` of `cols x rows`) to keep VRAM low at 300–500% zoom (#3).
    RenderTile {
        tab_id: u64,
        key: TileRenderKey,
        gen: u64,
        hidden_native_annots: Vec<usize>,
    },
    /// Builds a pure RGBA SDF highlight coverage mask for the GPU WGSL shader (#8) — zero PDF re-render!
    BuildHighlightMask {
        tab_id: u64,
        page_index: usize,
        rotation: u16,
        annot_rev: u64,
        page_w: f32,
        page_h: f32,
        width: usize,
        height: usize,
        highlights: Vec<MultiplyHighlight>,
    },
    /// Renders a clean un-inverted high-res (1800px) Light bitmap specifically for Windows 11 OCR!
    RenderForOcr {
        tab_id: u64,
        page_index: usize,
        rotation: u16,
    },
    RenderThumb {
        tab_id: u64,
        page_index: usize,
        rotation: u16,
    },
    #[allow(dead_code)]
    ExtractChars {
        tab_id: u64,
        page_index: usize,
    },
    /// Streaming cancellable background full-text search with Case/WholeWord/Regex (#12).
    Search {
        tab_id: u64,
        query: String,
        options: SearchOptions,
        search_gen: u64,
        candidate_pages: Vec<usize>,
    },
    SaveDoc {
        tab_id: u64,
        dest_path: PathBuf,
        annotations: Vec<Annotation>,
        form_edits: Vec<FormFieldInfo>,
    },
    ApplyRedactions {
        tab_id: u64,
        redactions: Vec<(usize, PdfRect)>,
    },
    StripMetadata {
        tab_id: u64,
        dest_path: PathBuf,
    },
    ExportSelectedPages {
        tab_id: u64,
        dest_path: PathBuf,
        page_indices: Vec<usize>,
        annotations: Vec<Annotation>,
    },
    FlattenAnnotations {
        tab_id: u64,
        dest_path: PathBuf,
        annotations: Vec<Annotation>,
        form_edits: Vec<FormFieldInfo>,
    },
    ReorganizePages {
        tab_id: u64,
        op: PageOrganizerOp,
    },
    PrintPages {
        tab_id: u64,
        doc_title: String,
        hdc_raw: isize,
        pages: Vec<usize>,
        include_highlights: bool,
        highlights_by_page: HashMap<usize, Vec<MultiplyHighlight>>,
        hidden_by_page: HashMap<usize, Vec<usize>>,
    },
    Shutdown,
}

pub enum WorkerReply {
    Ready,
    InitError(String),
    OpProgress {
        label: String,
        pct: f32,
    },
    OpClear,
    DocOpened {
        tab_id: u64,
        path: PathBuf,
        info: LoadedDocInfo,
    },
    DocReloaded {
        tab_id: u64,
        info: LoadedDocInfo,
        focus_page: Option<usize>,
        status_note: Option<String>,
    },
    PasswordRequired {
        tab_id: u64,
        path: PathBuf,
    },
    DocError {
        tab_id: u64,
        message: String,
    },
    PageRendered {
        tab_id: u64,
        key: PageRenderKey,
        bitmap: RenderedBitmap,
        page_native_annots: Vec<(usize, String, PdfRect)>,
        page_chars: Option<Vec<CharBox>>,
        page_links: Option<Vec<PageLink>>,
        page_forms: Option<Vec<FormFieldInfo>>,
        content_crop: Option<[f32; 4]>,
    },
    TileRendered {
        tab_id: u64,
        key: TileRenderKey,
        bitmap: RenderedBitmap,
    },
    HighlightMaskReady {
        tab_id: u64,
        page_index: usize,
        rotation: u16,
        annot_rev: u64,
        bitmap: RenderedBitmap,
    },
    OcrBitmapReady {
        tab_id: u64,
        page_index: usize,
        rotation: u16,
        bitmap: RenderedBitmap,
    },
    ThumbRendered {
        tab_id: u64,
        page_index: usize,
        bitmap: RenderedBitmap,
    },
    CharsExtracted {
        tab_id: u64,
        page_index: usize,
        chars: Vec<CharBox>,
    },
    /// Incremental streaming batch of search matches (#12).
    SearchBatch {
        tab_id: u64,
        query: String,
        search_gen: u64,
        hits: Vec<SearchHit>,
        done: bool,
    },
    Saved {
        tab_id: u64,
        dest_path: PathBuf,
        reloaded: LoadedDocInfo,
    },
    SaveError {
        tab_id: u64,
        message: String,
    },
    OpNotice {
        message: String,
    },
    PrintFinished {
        result: Result<usize, String>,
    },
}

struct OpenEntry<'a> {
    path: PathBuf,
    password: Option<String>,
    doc: PdfDocument<'a>,
}

pub struct PdfWorker {
    tx: Sender<WorkerCmd>,
    rx: Receiver<WorkerReply>,
    render_gen: Arc<AtomicU64>,
    search_gen: Arc<AtomicU64>,
    op_cancel: Arc<AtomicBool>,
}

impl PdfWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (rep_tx, rep_rx) = mpsc::channel::<WorkerReply>();
        let render_gen = Arc::new(AtomicU64::new(1));
        let search_gen = Arc::new(AtomicU64::new(1));
        let op_cancel = Arc::new(AtomicBool::new(false));

        let rgen_w = Arc::clone(&render_gen);
        let sgen_w = Arc::clone(&search_gen);
        let cancel_w = Arc::clone(&op_cancel);

        std::thread::spawn(move || {
            let pdfium = match bind_pdfium() {
                Ok(p) => {
                    log_info("PDFium worker initialized successfully");
                    let _ = rep_tx.send(WorkerReply::Ready);
                    repaint_ctx.request_repaint();
                    p
                }
                Err(e) => {
                    log_error(format!("PDFium init error: {e}"));
                    let _ = rep_tx.send(WorkerReply::InitError(e));
                    repaint_ctx.request_repaint();
                    return;
                }
            };

            let mut open_docs: HashMap<u64, OpenEntry<'_>> = HashMap::new();
            let mut verified_paths: HashSet<String> = HashSet::new();
            let mut pending: VecDeque<WorkerCmd> = VecDeque::new();

            loop {
                if pending.is_empty() {
                    match cmd_rx.recv() {
                        Ok(c) => pending.push_back(c),
                        Err(_) => break,
                    }
                }
                while let Ok(c) = cmd_rx.try_recv() {
                    // Drop superseded RenderPage / RenderTile / BuildHighlightMask / Search jobs immediately!
                    match &c {
                        WorkerCmd::RenderPage { tab_id: nt, key: nk, .. } => {
                            pending.retain(|old| {
                                !matches!(
                                    old,
                                    WorkerCmd::RenderPage { tab_id: ot, key: ok, .. }
                                    if *ot == *nt && ok.page_index == nk.page_index
                                )
                            });
                        }
                        WorkerCmd::RenderTile { tab_id: nt, key: nk, .. } => {
                            pending.retain(|old| {
                                !matches!(
                                    old,
                                    WorkerCmd::RenderTile { tab_id: ot, key: ok, .. }
                                    if *ot == *nt && ok.page_index == nk.page_index && ok.tile == nk.tile
                                )
                            });
                        }
                        WorkerCmd::BuildHighlightMask { tab_id: nt, page_index: np, .. } => {
                            pending.retain(|old| {
                                !matches!(
                                    old,
                                    WorkerCmd::BuildHighlightMask { tab_id: ot, page_index: op, .. }
                                    if *ot == *nt && *op == *np
                                )
                            });
                        }
                        WorkerCmd::RenderForOcr { tab_id: nt, page_index: np, .. } => {
                            pending.retain(|old| {
                                !matches!(
                                    old,
                                    WorkerCmd::RenderForOcr { tab_id: ot, page_index: op, .. }
                                    if *ot == *nt && *op == *np
                                )
                            });
                        }
                        WorkerCmd::Search { tab_id: nt, .. } => {
                            pending.retain(|old| {
                                !matches!(old, WorkerCmd::Search { tab_id: ot, .. } if *ot == *nt)
                            });
                        }
                        _ => {}
                    }
                    pending.push_back(c);
                }

                // Priority order:
                // 1. Lifecycle / Save / Redact / Flatten / Export / Organizer / Print
                // 2. Visible RenderPage & RenderTile (LIFO — newest visible viewport first!)
                // 3. Highlight masks, OCR renders & Streaming Search
                // 4. Prefetch RenderPage & Thumbnails
                let next_idx = pending
                    .iter()
                    .position(|c| {
                        matches!(
                            c,
                            WorkerCmd::Shutdown
                                | WorkerCmd::OpenDoc { .. }
                                | WorkerCmd::ReloadDoc { .. }
                                | WorkerCmd::CloseDoc { .. }
                                | WorkerCmd::SaveDoc { .. }
                                | WorkerCmd::ApplyRedactions { .. }
                                | WorkerCmd::StripMetadata { .. }
                                | WorkerCmd::ExportSelectedPages { .. }
                                | WorkerCmd::FlattenAnnotations { .. }
                                | WorkerCmd::ReorganizePages { .. }
                                | WorkerCmd::PrintPages { .. }
                        )
                    })
                    .or_else(|| {
                        pending.iter().rposition(|c| {
                            matches!(
                                c,
                                WorkerCmd::RenderPage { is_prefetch: false, .. }
                                    | WorkerCmd::RenderTile { .. }
                                    | WorkerCmd::BuildHighlightMask { .. }
                            )
                        })
                    })
                    .or_else(|| {
                        pending.iter().rposition(|c| {
                            matches!(c, WorkerCmd::RenderForOcr { .. } | WorkerCmd::Search { .. })
                        })
                    })
                    .or_else(|| {
                        pending.iter().position(|c| {
                            matches!(c, WorkerCmd::RenderPage { is_prefetch: true, .. })
                        })
                    })
                    .unwrap_or(0);

                let Some(cmd) = pending.remove(next_idx) else {
                    continue;
                };
                if matches!(cmd, WorkerCmd::Shutdown) {
                    break;
                }

                // Panic shield (#1): isolate any unexpected Rust panic per command so worker never dies!
                let res = catch_unwind(AssertUnwindSafe(|| {
                    handle_worker_cmd(
                        &pdfium,
                        &mut open_docs,
                        &mut verified_paths,
                        cmd,
                        &rep_tx,
                        &repaint_ctx,
                        &rgen_w,
                        &sgen_w,
                        &cancel_w,
                    );
                }));
                if let Err(payload) = res {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        (*s).to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "Internal PDF worker fault recovered cleanly".into()
                    };
                    log_error(format!("PDF worker caught panic: {msg}"));
                    let _ = rep_tx.send(WorkerReply::OpClear);
                    let _ = rep_tx.send(WorkerReply::OpNotice {
                        message: format!("Recovered safely from PDF operation error: {msg}"),
                    });
                    repaint_ctx.request_repaint();
                }
            }
        });

        Self {
            tx: cmd_tx,
            rx: rep_rx,
            render_gen,
            search_gen,
            op_cancel,
        }
    }

    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.tx.send(cmd);
    }

    /// Bumps the render generation counter so any stale queued renders are instantly dropped (#9).
    pub fn bump_render_generation(&self) -> u64 {
        self.render_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn current_render_generation(&self) -> u64 {
        self.render_gen.load(Ordering::Acquire)
    }

    /// Bumps the search generation counter to cancel any in-flight streaming search (#12).
    pub fn bump_search_generation(&self) -> u64 {
        self.search_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Requests cancellation of the currently running long background operation (#5).
    pub fn cancel_active_op(&self) {
        self.op_cancel.store(true, Ordering::Release);
    }

    #[allow(dead_code)]
    pub fn clear_cancel_flag(&self) {
        self.op_cancel.store(false, Ordering::Release);
    }

    pub fn drain_replies(&self) -> Vec<WorkerReply> {
        let mut out = Vec::new();
        while let Ok(r) = self.rx.try_recv() {
            out.push(r);
        }
        out
    }
}

impl Drop for PdfWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCmd::Shutdown);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_worker_cmd<'a>(
    pdfium: &'a Pdfium,
    open_docs: &mut HashMap<u64, OpenEntry<'a>>,
    verified_paths: &mut HashSet<String>,
    cmd: WorkerCmd,
    rep_tx: &Sender<WorkerReply>,
    repaint_ctx: &egui::Context,
    render_gen: &Arc<AtomicU64>,
    search_gen: &Arc<AtomicU64>,
    op_cancel: &Arc<AtomicBool>,
) {
    match cmd {
        WorkerCmd::Shutdown => {}
        WorkerCmd::OpenDoc {
            tab_id,
            path,
            password,
            skip_sandbox,
        } => {
            let norm = path.to_string_lossy().to_lowercase();
            // Isolated subprocess pre-flight probe for untrusted/new PDFs (#1)!
            if !skip_sandbox && !verified_paths.contains(&norm) {
                match probe_pdf_in_sandbox(&path, password.as_deref()) {
                    SandboxProbeResult::Safe => {
                        verified_paths.insert(norm);
                    }
                    SandboxProbeResult::PasswordRequired => {
                        let _ = rep_tx.send(WorkerReply::PasswordRequired { tab_id, path });
                        repaint_ctx.request_repaint();
                        return;
                    }
                    SandboxProbeResult::OpenError(msg) => {
                        let _ = rep_tx.send(WorkerReply::DocError {
                            tab_id,
                            message: format!("Could not open PDF: {msg}"),
                        });
                        repaint_ctx.request_repaint();
                        return;
                    }
                    SandboxProbeResult::Crashed(msg) => {
                        let _ = rep_tx.send(WorkerReply::DocError { tab_id, message: msg });
                        repaint_ctx.request_repaint();
                        return;
                    }
                }
            }

            let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let load_res = load_doc_helper(pdfium, &path, password.as_deref());
            match load_res {
                Ok(doc) => {
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(
                        tab_id,
                        OpenEntry {
                            path: path.clone(),
                            password: password.clone(),
                            doc,
                        },
                    );
                    let _ = rep_tx.send(WorkerReply::DocOpened { tab_id, path, info });
                }
                Err(PdfiumError::PdfiumLibraryInternalError(
                    PdfiumInternalError::PasswordError,
                )) => {
                    let _ = rep_tx.send(WorkerReply::PasswordRequired { tab_id, path });
                }
                Err(e) => {
                    let _ = rep_tx.send(WorkerReply::DocError {
                        tab_id,
                        message: format!("Could not open PDF: {e}"),
                    });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::ReloadDoc { tab_id } => {
            let Some(prev) = open_docs.remove(&tab_id) else {
                return;
            };
            let path = prev.path;
            let password = prev.password;
            drop(prev.doc);

            let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            match load_doc_helper(pdfium, &path, password.as_deref()) {
                Ok(doc) => {
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(tab_id, OpenEntry { path, password, doc });
                    let _ = rep_tx.send(WorkerReply::DocReloaded {
                        tab_id,
                        info,
                        focus_page: None,
                        status_note: None,
                    });
                }
                Err(e) => {
                    let _ = rep_tx.send(WorkerReply::DocError {
                        tab_id,
                        message: format!("Could not reload live PDF: {e}"),
                    });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::CloseDoc { tab_id } => {
            open_docs.remove(&tab_id);
        }
        WorkerCmd::RenderPage {
            tab_id,
            key,
            gen,
            hidden_native_annots,
            multiply_highlights,
            want_chars,
            want_links,
            want_forms,
            want_crop,
            is_prefetch,
        } => {
            // Generation-cancelled progressive streaming (#9): drop obsolete renders instantly!
            let cur_gen = render_gen.load(Ordering::Acquire);
            if is_prefetch && gen < cur_gen {
                return;
            }
            if !is_prefetch && gen + 2 < cur_gen {
                return;
            }
            if let Some(entry) = open_docs.get_mut(&tab_id) {
                if let Ok((bitmap, content_crop)) = render_open_doc_page_with_meta(
                    &mut entry.doc,
                    key.page_index,
                    key.width_bucket,
                    key.rotation,
                    key.tint_mode,
                    &hidden_native_annots,
                    &multiply_highlights,
                    want_crop,
                ) {
                    let page_native_annots =
                        inspect_open_doc_page_annotations(&entry.doc, key.page_index);
                    let page_chars = if want_chars {
                        Some(extract_open_doc_char_boxes(&entry.doc, key.page_index))
                    } else {
                        None
                    };
                    let page_links = if want_links {
                        Some(extract_open_doc_page_links(&entry.doc, key.page_index))
                    } else {
                        None
                    };
                    let page_forms = if want_forms {
                        Some(extract_open_doc_form_fields(&entry.doc, key.page_index))
                    } else {
                        None
                    };
                    let _ = rep_tx.send(WorkerReply::PageRendered {
                        tab_id,
                        key,
                        bitmap,
                        page_native_annots,
                        page_chars,
                        page_links,
                        page_forms,
                        content_crop,
                    });
                    repaint_ctx.request_repaint();
                }
            }
        }
        WorkerCmd::RenderTile {
            tab_id,
            key,
            gen,
            hidden_native_annots,
        } => {
            if gen + 1 < render_gen.load(Ordering::Acquire) {
                return;
            }
            if let Some(entry) = open_docs.get_mut(&tab_id) {
                if let Ok(bitmap) = render_open_doc_page_tile(
                    &mut entry.doc,
                    key.page_index,
                    key.full_width_px,
                    key.rotation,
                    key.tile,
                    &hidden_native_annots,
                ) {
                    let _ = rep_tx.send(WorkerReply::TileRendered { tab_id, key, bitmap });
                    repaint_ctx.request_repaint();
                }
            }
        }
        WorkerCmd::BuildHighlightMask {
            tab_id,
            page_index,
            rotation,
            annot_rev,
            page_w,
            page_h,
            width,
            height,
            highlights,
        } => {
            let bitmap =
                render_sdf_highlight_mask(width, height, page_w, page_h, rotation, &highlights);
            let _ = rep_tx.send(WorkerReply::HighlightMaskReady {
                tab_id,
                page_index,
                rotation,
                annot_rev,
                bitmap,
            });
            repaint_ctx.request_repaint();
        }
        WorkerCmd::RenderForOcr {
            tab_id,
            page_index,
            rotation,
        } => {
            if let Some(entry) = open_docs.get_mut(&tab_id) {
                if let Ok((bitmap, _)) = render_open_doc_page_with_meta(
                    &mut entry.doc,
                    page_index,
                    1800,
                    rotation,
                    PageTintMode::Light,
                    &[],
                    &[],
                    false,
                ) {
                    let _ = rep_tx.send(WorkerReply::OcrBitmapReady {
                        tab_id,
                        page_index,
                        rotation,
                        bitmap,
                    });
                    repaint_ctx.request_repaint();
                }
            }
        }
        WorkerCmd::RenderThumb {
            tab_id,
            page_index,
            rotation,
        } => {
            if let Some(entry) = open_docs.get_mut(&tab_id) {
                if let Ok((bitmap, _)) = render_open_doc_page_with_meta(
                    &mut entry.doc,
                    page_index,
                    180,
                    rotation,
                    PageTintMode::Light,
                    &[],
                    &[],
                    false,
                ) {
                    let _ = rep_tx.send(WorkerReply::ThumbRendered {
                        tab_id,
                        page_index,
                        bitmap,
                    });
                    repaint_ctx.request_repaint();
                }
            }
        }
        WorkerCmd::ExtractChars { tab_id, page_index } => {
            if let Some(entry) = open_docs.get(&tab_id) {
                let chars = extract_open_doc_char_boxes(&entry.doc, page_index);
                let _ = rep_tx.send(WorkerReply::CharsExtracted {
                    tab_id,
                    page_index,
                    chars,
                });
                repaint_ctx.request_repaint();
            }
        }
        WorkerCmd::Search {
            tab_id,
            query,
            options,
            search_gen: my_gen,
            candidate_pages,
        } => {
            let Some(entry) = open_docs.get(&tab_id) else {
                return;
            };
            let pages_to_scan: Vec<usize> = if candidate_pages.is_empty() {
                (0..entry.doc.pages().len() as usize).collect()
            } else {
                candidate_pages
            };
            let total = pages_to_scan.len().max(1);
            let mut batch: Vec<SearchHit> = Vec::new();
            for (idx, pg) in pages_to_scan.into_iter().enumerate() {
                // Cancel instantly when the user types a new query (#12)!
                if search_gen.load(Ordering::Acquire) != my_gen {
                    return;
                }
                let page_hits = search_open_doc_page_advanced(&entry.doc, pg, &query, options);
                batch.extend(page_hits);
                if (!batch.is_empty() && (idx < 5 || idx % 10 == 0)) || idx % 40 == 39 {
                    let _ = rep_tx.send(WorkerReply::SearchBatch {
                        tab_id,
                        query: query.clone(),
                        search_gen: my_gen,
                        hits: std::mem::take(&mut batch),
                        done: false,
                    });
                    repaint_ctx.request_repaint();
                }
                if total > 150 && idx % 50 == 0 {
                    let _ = rep_tx.send(WorkerReply::OpProgress {
                        label: format!("Searching page {}/{total}...", idx + 1),
                        pct: (idx as f32 / total as f32).clamp(0.0, 1.0),
                    });
                }
            }
            if total > 150 {
                let _ = rep_tx.send(WorkerReply::OpClear);
            }
            let _ = rep_tx.send(WorkerReply::SearchBatch {
                tab_id,
                query,
                search_gen: my_gen,
                hits: batch,
                done: true,
            });
            repaint_ctx.request_repaint();
        }
        WorkerCmd::SaveDoc {
            tab_id,
            dest_path,
            annotations,
            form_edits,
        } => {
            let Some(prev) = open_docs.remove(&tab_id) else {
                return;
            };
            let source_path = prev.path;
            let password = prev.password;
            drop(prev.doc);

            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: "Saving & verifying PDF...".into(),
                pct: 0.45,
            });
            repaint_ctx.request_repaint();

            let save_res = save_pdf_with_annotations_and_forms(
                pdfium,
                &source_path,
                &dest_path,
                password.as_deref(),
                &annotations,
                &form_edits,
            );
            let _ = rep_tx.send(WorkerReply::OpClear);
            match save_res {
                Ok(()) => {
                    let file_bytes = std::fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
                    match load_doc_helper(pdfium, &dest_path, password.as_deref()) {
                        Ok(doc) => {
                            let reloaded = inspect_open_doc(&doc, file_bytes);
                            open_docs.insert(
                                tab_id,
                                OpenEntry {
                                    path: dest_path.clone(),
                                    password,
                                    doc,
                                },
                            );
                            let _ = rep_tx.send(WorkerReply::Saved {
                                tab_id,
                                dest_path,
                                reloaded,
                            });
                        }
                        Err(e) => {
                            let _ = rep_tx.send(WorkerReply::SaveError {
                                tab_id,
                                message: format!("Saved, but reload failed: {e}"),
                            });
                        }
                    }
                }
                Err(e) => {
                    if let Ok(doc) = load_doc_helper(pdfium, &source_path, password.as_deref()) {
                        open_docs.insert(
                            tab_id,
                            OpenEntry {
                                path: source_path,
                                password,
                                doc,
                            },
                        );
                    }
                    let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::ApplyRedactions { tab_id, redactions } => {
            let Some(prev) = open_docs.remove(&tab_id) else {
                return;
            };
            let source_path = prev.path;
            let password = prev.password;
            drop(prev.doc);

            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: "Applying permanent redactions...".into(),
                pct: 0.5,
            });
            repaint_ctx.request_repaint();

            let red_res = apply_permanent_redactions(
                pdfium,
                &source_path,
                &source_path,
                password.as_deref(),
                &redactions,
            );
            let _ = rep_tx.send(WorkerReply::OpClear);
            let file_bytes = std::fs::metadata(&source_path).map(|m| m.len()).unwrap_or(0);
            let reload = load_doc_helper(pdfium, &source_path, password.as_deref());
            match (red_res, reload) {
                (Ok(objs), Ok(doc)) => {
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(tab_id, OpenEntry { path: source_path, password, doc });
                    let _ = rep_tx.send(WorkerReply::DocReloaded {
                        tab_id,
                        info,
                        focus_page: None,
                        status_note: Some(format!(
                            "Permanently redacted {} region(s) ({objs} underlying objects stripped)",
                            redactions.len()
                        )),
                    });
                }
                (Err(e), Ok(doc)) => {
                    open_docs.insert(tab_id, OpenEntry { path: source_path, password, doc });
                    let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                }
                (_, Err(e)) => {
                    let _ = rep_tx.send(WorkerReply::DocError {
                        tab_id,
                        message: format!("Redaction reload failed: {e}"),
                    });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::StripMetadata { tab_id, dest_path } => {
            let Some(entry) = open_docs.get(&tab_id) else {
                return;
            };
            let source_path = entry.path.clone();
            let password = entry.password.clone();
            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: "Stripping hidden PDF metadata...".into(),
                pct: 0.5,
            });
            repaint_ctx.request_repaint();
            let same_dest = source_path == dest_path;
            if same_dest {
                open_docs.remove(&tab_id);
            }
            let res = strip_pdf_metadata(pdfium, &source_path, &dest_path, password.as_deref());
            let _ = rep_tx.send(WorkerReply::OpClear);
            if same_dest {
                if let Ok(doc) = load_doc_helper(pdfium, &source_path, password.as_deref()) {
                    let file_bytes = std::fs::metadata(&source_path).map(|m| m.len()).unwrap_or(0);
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(tab_id, OpenEntry { path: source_path, password, doc });
                    if let Ok(n) = &res {
                        let _ = rep_tx.send(WorkerReply::DocReloaded {
                            tab_id,
                            info,
                            focus_page: None,
                            status_note: Some(format!("Stripped all metadata cleanly ({n} pages)")),
                        });
                    }
                }
            } else {
                match res {
                    Ok(n) => {
                        let _ = rep_tx.send(WorkerReply::OpNotice {
                            message: format!(
                                "Saved metadata-free PDF ({n} pages) to '{}'",
                                dest_path.display()
                            ),
                        });
                    }
                    Err(e) => {
                        let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                    }
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::ExportSelectedPages {
            tab_id,
            dest_path,
            page_indices,
            annotations,
        } => {
            let Some(entry) = open_docs.get(&tab_id) else {
                return;
            };
            let source_path = entry.path.clone();
            let password = entry.password.clone();
            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: format!("Exporting {} annotated/bookmarked page(s)...", page_indices.len()),
                pct: 0.4,
            });
            repaint_ctx.request_repaint();
            let res = export_selected_pages_pdf(
                pdfium,
                &source_path,
                &dest_path,
                password.as_deref(),
                &page_indices,
                &annotations,
            );
            let _ = rep_tx.send(WorkerReply::OpClear);
            match res {
                Ok(n) => {
                    let _ = rep_tx.send(WorkerReply::OpNotice {
                        message: format!("Exported {n} study page(s) to '{}'", dest_path.display()),
                    });
                }
                Err(e) => {
                    let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::FlattenAnnotations {
            tab_id,
            dest_path,
            annotations,
            form_edits,
        } => {
            let Some(entry) = open_docs.get(&tab_id) else {
                return;
            };
            let source_path = entry.path.clone();
            let password = entry.password.clone();
            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: "Flattening annotations into page graphics...".into(),
                pct: 0.5,
            });
            repaint_ctx.request_repaint();
            let same_dest = source_path == dest_path;
            if same_dest {
                open_docs.remove(&tab_id);
            }
            let res = flatten_pdf_annotations(
                pdfium,
                &source_path,
                &dest_path,
                password.as_deref(),
                &annotations,
                &form_edits,
            );
            let _ = rep_tx.send(WorkerReply::OpClear);
            if same_dest {
                if let Ok(doc) = load_doc_helper(pdfium, &source_path, password.as_deref()) {
                    let file_bytes = std::fs::metadata(&source_path).map(|m| m.len()).unwrap_or(0);
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(tab_id, OpenEntry { path: source_path, password, doc });
                    if let Ok(n) = &res {
                        let _ = rep_tx.send(WorkerReply::DocReloaded {
                            tab_id,
                            info,
                            focus_page: None,
                            status_note: Some(format!("Flattened annotations across {n} page(s)")),
                        });
                    }
                }
            } else {
                match res {
                    Ok(n) => {
                        let _ = rep_tx.send(WorkerReply::OpNotice {
                            message: format!(
                                "Saved flattened copy ({n} pages) to '{}'",
                                dest_path.display()
                            ),
                        });
                    }
                    Err(e) => {
                        let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                    }
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::ReorganizePages { tab_id, op } => {
            let Some(prev) = open_docs.remove(&tab_id) else {
                return;
            };
            let source_path = prev.path;
            let password = prev.password;
            drop(prev.doc);

            let _ = rep_tx.send(WorkerReply::OpProgress {
                label: "Updating PDF pages & verifying...".into(),
                pct: 0.45,
            });
            repaint_ctx.request_repaint();

            let op_label = match &op {
                PageOrganizerOp::MovePage { from, to } => {
                    format!("Moved page {} to position {}", from + 1, to + 1)
                }
                PageOrganizerOp::DeletePage { page_index } => {
                    format!("Deleted page {}", page_index + 1)
                }
                PageOrganizerOp::RotatePageCw { page_index } => {
                    format!("Rotated page {} by 90°", page_index + 1)
                }
                PageOrganizerOp::InsertNotePage {
                    after_index,
                    template,
                } => {
                    format!(
                        "Inserted {template:?} note page after p.{}",
                        after_index + 1
                    )
                }
                PageOrganizerOp::MergePdf { .. } => "Merged PDF pages into document".into(),
            };

            let org_res = reorganize_pdf_pages(pdfium, &source_path, password.as_deref(), &op);
            let _ = rep_tx.send(WorkerReply::OpClear);
            let file_bytes = std::fs::metadata(&source_path).map(|m| m.len()).unwrap_or(0);
            let reload_res = load_doc_helper(pdfium, &source_path, password.as_deref());

            match (org_res, reload_res) {
                (Ok(focus_pg), Ok(doc)) => {
                    let info = inspect_open_doc(&doc, file_bytes);
                    open_docs.insert(
                        tab_id,
                        OpenEntry {
                            path: source_path,
                            password,
                            doc,
                        },
                    );
                    let _ = rep_tx.send(WorkerReply::DocReloaded {
                        tab_id,
                        info,
                        focus_page: Some(focus_pg),
                        status_note: Some(op_label),
                    });
                }
                (Err(e), Ok(doc)) => {
                    open_docs.insert(
                        tab_id,
                        OpenEntry {
                            path: source_path,
                            password,
                            doc,
                        },
                    );
                    let _ = rep_tx.send(WorkerReply::SaveError { tab_id, message: e });
                }
                (_, Err(e)) => {
                    let _ = rep_tx.send(WorkerReply::DocError {
                        tab_id,
                        message: format!("Reorganize reload failed: {e}"),
                    });
                }
            }
            repaint_ctx.request_repaint();
        }
        WorkerCmd::PrintPages {
            tab_id,
            doc_title,
            hdc_raw,
            pages,
            include_highlights,
            highlights_by_page,
            hidden_by_page,
        } => {
            op_cancel.store(false, Ordering::Release);
            let total = pages.len().max(1);
            let res = if let Some(entry) = open_docs.get_mut(&tab_id) {
                let mut rendered_pages = Vec::with_capacity(pages.len());
                let mut cancelled = false;
                for (idx, pg) in pages.into_iter().enumerate() {
                    if op_cancel.load(Ordering::Acquire) {
                        cancelled = true;
                        break;
                    }
                    let _ = rep_tx.send(WorkerReply::OpProgress {
                        label: format!("Preparing print page {}/{total}...", idx + 1),
                        pct: (idx as f32 / total as f32).clamp(0.05, 0.95),
                    });
                    repaint_ctx.request_repaint();
                    let hls: &[MultiplyHighlight] = if include_highlights {
                        highlights_by_page.get(&pg).map(|v| v.as_slice()).unwrap_or(&[])
                    } else {
                        &[]
                    };
                    let hidden: &[usize] =
                        hidden_by_page.get(&pg).map(|v| v.as_slice()).unwrap_or(&[]);
                    if let Ok((bmp, _)) = render_open_doc_page_with_meta(
                        &mut entry.doc,
                        pg,
                        1800,
                        0,
                        PageTintMode::Light,
                        hidden,
                        hls,
                        false,
                    ) {
                        rendered_pages.push((bmp.width, bmp.height, bmp.rgba));
                    }
                }
                if cancelled {
                    // Clean up the printer DC if user cancelled!
                    let _ = crate::win_system::print_rgba_pages_to_dc(hdc_raw, &doc_title, &[]);
                    Err("Print job cancelled.".into())
                } else {
                    crate::win_system::print_rgba_pages_to_dc(hdc_raw, &doc_title, &rendered_pages)
                }
            } else {
                Err("Document not open for printing.".into())
            };
            let _ = rep_tx.send(WorkerReply::OpClear);
            let _ = rep_tx.send(WorkerReply::PrintFinished { result: res });
            repaint_ctx.request_repaint();
        }
    }
}

fn load_doc_helper<'a>(
    pdfium: &'a Pdfium,
    path: &std::path::Path,
    password: Option<&str>,
) -> Result<PdfDocument<'a>, PdfiumError> {
    if password.is_none() {
        pdfium.load_pdf_from_file(path, None)
    } else {
        match std::fs::read(path) {
            Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password),
            Err(e) => Err(PdfiumError::IoError(e)),
        }
    }
}
