use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use pdfium_render::prelude::*;

use crate::models::{Annotation, CharBox, PageLink};
use crate::pdf_engine::{
    bind_pdfium, extract_open_doc_char_boxes, extract_open_doc_page_links, inspect_open_doc,
    inspect_open_doc_page_annotations, render_open_doc_page_with_meta, reorganize_pdf_pages,
    save_pdf_with_annotations, search_open_doc_pages, LoadedDocInfo, MultiplyHighlight,
    PageOrganizerOp, PageTintMode, RenderedBitmap, SearchHit,
};

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct PageRenderKey {
    pub page_index: usize,
    pub width_bucket: u32,
    pub rotation: u16,
    pub tint_mode: PageTintMode,
    pub annot_rev: u64,
}

pub enum WorkerCmd {
    OpenDoc {
        tab_id: u64,
        path: PathBuf,
        password: Option<String>,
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
        hidden_native_annots: Vec<usize>,
        multiply_highlights: Vec<MultiplyHighlight>,
        want_chars: bool,
        want_links: bool,
        want_crop: bool,
        is_prefetch: bool,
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
    Search {
        tab_id: u64,
        query: String,
        candidate_pages: Vec<usize>,
    },
    SaveDoc {
        tab_id: u64,
        dest_path: PathBuf,
        annotations: Vec<Annotation>,
    },
    ReorganizePages {
        tab_id: u64,
        op: PageOrganizerOp,
    },
    /// Renders selected pages at print resolution (1800px) and sends straight to the Windows printer DC!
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
        page_native_annots: Vec<(usize, String, crate::models::PdfRect)>,
        page_chars: Option<Vec<CharBox>>,
        page_links: Option<Vec<PageLink>>,
        content_crop: Option<[f32; 4]>,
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
    SearchFinished {
        tab_id: u64,
        query: String,
        hits: Vec<SearchHit>,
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
    PrintFinished {
        result: Result<usize, String>,
    },
}

struct OpenEntry<'a> {
    path: PathBuf,
    password: Option<String>,
    doc: PdfDocument<'a>,
}

/// Dedicated background PDFium worker: keeps every open PDF handle alive, prioritizes visible
/// page renders (LIFO) ahead of background prefetches & thumbnails, handles Page Organizer atomic
/// mutations, OCR clean renders, and native Windows printing off the UI thread!
pub struct PdfWorker {
    tx: Sender<WorkerCmd>,
    rx: Receiver<WorkerReply>,
}

impl PdfWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (rep_tx, rep_rx) = mpsc::channel::<WorkerReply>();

        std::thread::spawn(move || {
            let pdfium = match bind_pdfium() {
                Ok(p) => {
                    let _ = rep_tx.send(WorkerReply::Ready);
                    repaint_ctx.request_repaint();
                    p
                }
                Err(e) => {
                    let _ = rep_tx.send(WorkerReply::InitError(e));
                    repaint_ctx.request_repaint();
                    return;
                }
            };

            let mut open_docs: HashMap<u64, OpenEntry<'_>> = HashMap::new();
            let mut pending: std::collections::VecDeque<WorkerCmd> = std::collections::VecDeque::new();

            loop {
                if pending.is_empty() {
                    match cmd_rx.recv() {
                        Ok(c) => pending.push_back(c),
                        Err(_) => break,
                    }
                }
                while let Ok(c) = cmd_rx.try_recv() {
                    // Drop superseded RenderPage jobs for the same (tab, page)
                    if let WorkerCmd::RenderPage {
                        tab_id: nt,
                        key: ref nk,
                        ..
                    } = c
                    {
                        pending.retain(|old| {
                            !matches!(
                                old,
                                WorkerCmd::RenderPage { tab_id: ot, key: ok, .. }
                                if *ot == nt && ok.page_index == nk.page_index
                            )
                        });
                    }
                    if let WorkerCmd::RenderForOcr {
                        tab_id: nt,
                        page_index: np,
                        ..
                    } = c
                    {
                        pending.retain(|old| {
                            !matches!(
                                old,
                                WorkerCmd::RenderForOcr { tab_id: ot, page_index: op, .. }
                                if *ot == nt && *op == np
                            )
                        });
                    }
                    pending.push_back(c);
                }

                // Priority order:
                // 1. Lifecycle / Save / Organizer / Print commands
                // 2. Visible (non-prefetch) RenderPage (LIFO — newest visible page first!)
                // 3. Clean OCR renders & Search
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
                                | WorkerCmd::ReorganizePages { .. }
                                | WorkerCmd::PrintPages { .. }
                        )
                    })
                    .or_else(|| {
                        pending.iter().rposition(|c| {
                            matches!(c, WorkerCmd::RenderPage { is_prefetch: false, .. })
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

                match cmd {
                    WorkerCmd::Shutdown => break,
                    WorkerCmd::OpenDoc {
                        tab_id,
                        path,
                        password,
                    } => {
                        let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        let load_res = if password.is_none() {
                            pdfium.load_pdf_from_file(&path, None)
                        } else {
                            match std::fs::read(&path) {
                                Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
                                Err(e) => Err(PdfiumError::IoError(e)),
                            }
                        };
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
                                let _ = rep_tx.send(WorkerReply::DocOpened {
                                    tab_id,
                                    path,
                                    info,
                                });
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
                            continue;
                        };
                        let path = prev.path;
                        let password = prev.password;
                        drop(prev.doc);

                        let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        let load_res = if password.is_none() {
                            pdfium.load_pdf_from_file(&path, None)
                        } else {
                            match std::fs::read(&path) {
                                Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
                                Err(e) => Err(PdfiumError::IoError(e)),
                            }
                        };
                        match load_res {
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
                        hidden_native_annots,
                        multiply_highlights,
                        want_chars,
                        want_links,
                        want_crop,
                        ..
                    } => {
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
                                let _ = rep_tx.send(WorkerReply::PageRendered {
                                    tab_id,
                                    key,
                                    bitmap,
                                    page_native_annots,
                                    page_chars,
                                    page_links,
                                    content_crop,
                                });
                                repaint_ctx.request_repaint();
                            }
                        }
                    }
                    WorkerCmd::RenderForOcr {
                        tab_id,
                        page_index,
                        rotation,
                    } => {
                        if let Some(entry) = open_docs.get_mut(&tab_id) {
                            // Always render clean Light-mode 1800px bitmap for rock-solid OCR accuracy!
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
                        candidate_pages,
                    } => {
                        if let Some(entry) = open_docs.get(&tab_id) {
                            let hits = search_open_doc_pages(&entry.doc, &query, &candidate_pages);
                            let _ = rep_tx.send(WorkerReply::SearchFinished { tab_id, query, hits });
                            repaint_ctx.request_repaint();
                        }
                    }
                    WorkerCmd::SaveDoc {
                        tab_id,
                        dest_path,
                        annotations,
                    } => {
                        let Some(prev) = open_docs.remove(&tab_id) else {
                            continue;
                        };
                        let source_path = prev.path;
                        let password = prev.password;
                        drop(prev.doc);

                        let save_res = save_pdf_with_annotations(
                            &pdfium,
                            &source_path,
                            &dest_path,
                            password.as_deref(),
                            &annotations,
                        );
                        match save_res {
                            Ok(()) => {
                                let file_bytes = std::fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
                                let reload_res = if password.is_none() {
                                    pdfium.load_pdf_from_file(&dest_path, None)
                                } else {
                                    match std::fs::read(&dest_path) {
                                        Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
                                        Err(e) => Err(PdfiumError::IoError(e)),
                                    }
                                };
                                match reload_res {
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
                                let reopen_res = if password.is_none() {
                                    pdfium.load_pdf_from_file(&source_path, None)
                                } else {
                                    match std::fs::read(&source_path) {
                                        Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
                                        Err(io_e) => Err(PdfiumError::IoError(io_e)),
                                    }
                                };
                                if let Ok(doc) = reopen_res {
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
                    WorkerCmd::ReorganizePages { tab_id, op } => {
                        let Some(prev) = open_docs.remove(&tab_id) else {
                            continue;
                        };
                        let source_path = prev.path;
                        let password = prev.password;
                        drop(prev.doc);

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
                            PageOrganizerOp::InsertNotePage { after_index, template } => {
                                format!("Inserted {template:?} note page after p.{}", after_index + 1)
                            }
                            PageOrganizerOp::MergePdf { .. } => "Merged PDF pages into document".into(),
                        };

                        let org_res = reorganize_pdf_pages(&pdfium, &source_path, password.as_deref(), &op);
                        let file_bytes = std::fs::metadata(&source_path).map(|m| m.len()).unwrap_or(0);
                        let reload_res = if password.is_none() {
                            pdfium.load_pdf_from_file(&source_path, None)
                        } else {
                            match std::fs::read(&source_path) {
                                Ok(bytes) => pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()),
                                Err(e) => Err(PdfiumError::IoError(e)),
                            }
                        };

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
                        let res = if let Some(entry) = open_docs.get_mut(&tab_id) {
                            let mut rendered_pages = Vec::with_capacity(pages.len());
                            for pg in pages {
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
                            crate::win_system::print_rgba_pages_to_dc(hdc_raw, &doc_title, &rendered_pages)
                        } else {
                            Err("Document not open for printing.".into())
                        };
                        let _ = rep_tx.send(WorkerReply::PrintFinished { result: res });
                        repaint_ctx.request_repaint();
                    }
                }
            }
        });

        Self { tx: cmd_tx, rx: rep_rx }
    }

    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.tx.send(cmd);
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
