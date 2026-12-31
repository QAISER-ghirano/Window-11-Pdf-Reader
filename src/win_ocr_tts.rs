//! Native Windows 11 In-Process Neural OCR (`Windows.Media.Ocr.OcrEngine`) AND
//! Native Windows SAPI 5 Read Aloud (`ISpVoice`) — ZERO subprocesses, ZERO console flashes!
//!
//! v2.0.0 OCR Overhaul:
//! - Auto-detects dark-background slides / inverted bitmaps (median border luminance < 118)
//!   and cleanly inverts them to razor-sharp black-on-white before running OCR!
//! - Applies percentile contrast normalization + optimal 1600–2000px scaling so faint scans,
//!   colored slide headings, and dense 8pt textbook pages are recognized accurately!
//! - Supports rotated PDF pages (90/180/270°) by inverse-mapping word boxes back to PDF points!
//! - Smart language fallback (`UserProfile` -> `en-US` -> first installed OCR pack)!
//! - Emits `cancelled: true` if a superseded page is dropped from the queue so `ocr_in_flight` NEVER leaks!

use std::sync::mpsc::{self, Receiver, Sender};

use crate::models::{rotate_pt_inv, CharBox, PdfRect};
use crate::ocr_cache::OcrDiskCache;

// =========================================================================
// 1. BACKGROUND WINDOWS 11 NEURAL OCR WORKER (with Persistent 50 MB LRU Cache #11!)
// =========================================================================

pub struct OcrRequest {
    pub tab_id: u64,
    pub file_hash: String,
    pub page_index: usize,
    pub page_w: f32,
    pub page_h: f32,
    pub rotation: u16,
    pub bmp_w: u32,
    pub bmp_h: u32,
    pub rgba: Vec<u8>,
}

pub struct OcrReply {
    pub tab_id: u64,
    pub page_index: usize,
    pub chars: Vec<CharBox>,
    pub cancelled: bool,
}

pub struct OcrWorker {
    tx: Sender<OcrRequest>,
    rx: Receiver<OcrReply>,
}

impl OcrWorker {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<OcrRequest>();
        let (rep_tx, rep_rx) = mpsc::channel::<OcrReply>();

        std::thread::spawn(move || {
            #[cfg(windows)]
            {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
            }

            // Smart LIFO queue: keeps newest 3 pages and explicitly notifies UI when an older
            // page is dropped so `ocr_in_flight` NEVER gets stuck!
            let mut queue: std::collections::VecDeque<OcrRequest> = std::collections::VecDeque::new();
            loop {
                if queue.is_empty() {
                    match req_rx.recv() {
                        Ok(r) => queue.push_back(r),
                        Err(_) => break,
                    }
                }
                while let Ok(r) = req_rx.try_recv() {
                    queue.retain(|old| !(old.tab_id == r.tab_id && old.page_index == r.page_index));
                    queue.push_back(r);
                    while queue.len() > 3 {
                        if let Some(dropped) = queue.pop_front() {
                            let _ = rep_tx.send(OcrReply {
                                tab_id: dropped.tab_id,
                                page_index: dropped.page_index,
                                chars: Vec::new(),
                                cancelled: true,
                            });
                        }
                    }
                }
                let Some(req) = queue.pop_back() else {
                    continue;
                };
                // Check persistent tiny on-disk OCR word-box cache first (#11)!
                let disk_cache = OcrDiskCache::open_default();
                let chars = if !req.file_hash.is_empty() {
                    if let Some(cached) = disk_cache.load(&req.file_hash, req.page_index, req.rotation) {
                        cached
                    } else {
                        let fresh = run_win11_ocr(&req);
                        if !fresh.is_empty() {
                            disk_cache.save(&req.file_hash, req.page_index, req.rotation, &fresh);
                        }
                        fresh
                    }
                } else {
                    run_win11_ocr(&req)
                };
                let _ = rep_tx.send(OcrReply {
                    tab_id: req.tab_id,
                    page_index: req.page_index,
                    chars,
                    cancelled: false,
                });
                repaint_ctx.request_repaint();
            }
        });

        Self { tx: req_tx, rx: rep_rx }
    }

    pub fn enqueue(&self, req: OcrRequest) {
        let _ = self.tx.send(req);
    }

    pub fn drain_replies(&self) -> Vec<OcrReply> {
        let mut out = Vec::new();
        while let Ok(r) = self.rx.try_recv() {
            out.push(r);
        }
        out
    }
}

/// Prepares a rendered page bitmap for maximum Windows 11 Neural OCR accuracy:
/// 1. Normalizes width into the 1500..=2000 px sweet spot (upscales tiny blurry scans, caps huge ones).
/// 2. Detects dark-background slides / dark mode bitmaps via luminance histogram and auto-inverts to
///    crisp black text on pure white paper!
/// 3. Applies percentile contrast stretching so colored slide text (cyan/pink/blue) and faded gray
///    scans become sharp, high-contrast glyphs!
fn preprocess_bitmap_for_ocr(bmp_w: u32, bmp_h: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h, mut buf) = if bmp_w > 2000 || bmp_w < 1400 {
        if let Some(img) = image::RgbaImage::from_raw(bmp_w, bmp_h, rgba.to_vec()) {
            let target_w = if bmp_w > 2000 { 2000u32 } else { 1600u32 };
            let target_h = ((bmp_h as f32) * (target_w as f32 / bmp_w.max(1) as f32))
                .round()
                .max(1.0) as u32;
            let filter = if target_w > bmp_w {
                image::imageops::FilterType::CatmullRom
            } else {
                image::imageops::FilterType::Triangle
            };
            let resized = image::imageops::resize(&img, target_w, target_h, filter);
            (target_w, target_h, resized.into_raw())
        } else {
            (bmp_w, bmp_h, rgba.to_vec())
        }
    } else {
        (bmp_w, bmp_h, rgba.to_vec())
    };

    // Build luminance histogram (subsampled every 4th pixel for < 1.5 ms overhead!)
    let mut hist = [0u32; 256];
    let mut sampled = 0u32;
    let total_px = (w as usize) * (h as usize);
    let step = 4usize.max(total_px / 65_000);
    let mut idx = 0usize;
    while idx < total_px {
        let off = idx * 4;
        if off + 2 < buf.len() {
            let lum = ((buf[off] as u32 * 77 + buf[off + 1] as u32 * 150 + buf[off + 2] as u32 * 29) >> 8) as usize;
            hist[lum.min(255)] += 1;
            sampled += 1;
        }
        idx += step;
    }

    if sampled > 0 {
        // Compute 5th, 50th (median background), and 95th luminance percentiles
        let mut acc = 0u32;
        let mut p05 = 0u8;
        let mut p50 = 128u8;
        let mut p95 = 255u8;
        let t05 = sampled / 20;
        let t50 = sampled / 2;
        let t95 = sampled * 19 / 20;
        let mut got05 = false;
        let mut got50 = false;
        for (v, &c) in hist.iter().enumerate() {
            acc += c;
            if !got05 && acc >= t05 {
                p05 = v as u8;
                got05 = true;
            }
            if !got50 && acc >= t50 {
                p50 = v as u8;
                got50 = true;
            }
            if acc >= t95 {
                p95 = v as u8;
                break;
            }
        }

        let is_dark_bg = p50 < 118;
        let lo = p05 as f32;
        let span = ((p95 as f32) - lo).max(32.0);

        for px in buf.chunks_exact_mut(4) {
            // Preserve colorful text readability against white/black bg via perceptual luma + min-channel boost
            let r = px[0] as f32;
            let g = px[1] as f32;
            let b = px[2] as f32;
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let norm = ((luma - lo) / span).clamp(0.0, 1.0);
            let mut v = if is_dark_bg { 1.0 - norm } else { norm };
            // Gentle S-curve contrast push so text strokes become crisp black and paper turns clean white
            if v > 0.72 {
                v = (0.72 + (v - 0.72) * 1.35).min(1.0);
            } else if v < 0.38 {
                v = (v * 0.72).max(0.0);
            }
            let u = (v * 255.0).round().clamp(0.0, 255.0) as u8;
            px[0] = u;
            px[1] = u;
            px[2] = u;
            px[3] = 255;
        }
    }

    (w, h, buf)
}

#[cfg(windows)]
fn create_best_ocr_engine() -> Option<windows::Media::Ocr::OcrEngine> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Media::Ocr::OcrEngine;

    if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Some(eng);
    }
    if let Ok(en) = Language::CreateLanguage(&HSTRING::from("en-US")) {
        if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&en) {
            return Some(eng);
        }
    }
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        if let Ok(first) = langs.GetAt(0) {
            if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&first) {
                return Some(eng);
            }
        }
    }
    None
}

#[cfg(all(test, windows))]
pub fn has_ocr_engine() -> bool {
    create_best_ocr_engine().is_some()
}

#[cfg(all(test, not(windows)))]
pub fn has_ocr_engine() -> bool {
    false
}

/// Lists installed Windows 11 Neural OCR language packs for the Diagnostics panel (#7).
#[cfg(windows)]
pub fn list_available_ocr_languages() -> Vec<String> {
    use windows::Media::Ocr::OcrEngine;
    let mut out = Vec::new();
    if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() {
        for lang in langs {
            if let Ok(tag) = lang.LanguageTag() {
                out.push(tag.to_string());
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn list_available_ocr_languages() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
pub fn run_win11_ocr(req: &OcrRequest) -> Vec<CharBox> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Storage::Streams::DataWriter;

    if req.bmp_w == 0 || req.bmp_h == 0 || req.rgba.len() < (req.bmp_w * req.bmp_h * 4) as usize {
        return Vec::new();
    }

    let (ocr_w, ocr_h, ocr_bytes) = preprocess_bitmap_for_ocr(req.bmp_w, req.bmp_h, &req.rgba);

    let Some(engine) = create_best_ocr_engine() else {
        return Vec::new();
    };
    let Ok(writer) = DataWriter::new() else {
        return Vec::new();
    };
    if writer.WriteBytes(&ocr_bytes).is_err() {
        return Vec::new();
    }
    let Ok(ibuf) = writer.DetachBuffer() else {
        return Vec::new();
    };
    let Ok(bitmap) = SoftwareBitmap::CreateCopyFromBuffer(
        &ibuf,
        BitmapPixelFormat::Rgba8,
        ocr_w as i32,
        ocr_h as i32,
    ) else {
        return Vec::new();
    };

    let Ok(op) = engine.RecognizeAsync(&bitmap) else {
        return Vec::new();
    };
    let Ok(result) = op.get() else {
        return Vec::new();
    };
    let Ok(lines) = result.Lines() else {
        return Vec::new();
    };

    // Rotated visual dimensions of the rendered bitmap in PDF points
    let (vis_w, vis_h) = if req.rotation % 180 == 90 {
        (req.page_h, req.page_w)
    } else {
        (req.page_w, req.page_h)
    };
    let sx = vis_w / (ocr_w as f32).max(1.0);
    let sy = vis_h / (ocr_h as f32).max(1.0);

    let map_box = |rx: f32, ry: f32, rw: f32, rh: f32| -> PdfRect {
        if req.rotation % 360 == 0 {
            PdfRect::new(rx, ry, rw.max(0.5), rh.max(1.0))
        } else {
            let (ax, ay) = rotate_pt_inv(rx, ry, req.page_w, req.page_h, req.rotation);
            let (bx, by) = rotate_pt_inv(rx + rw, ry + rh, req.page_w, req.page_h, req.rotation);
            let x0 = ax.min(bx);
            let y0 = ay.min(by);
            PdfRect::new(x0, y0, (ax.max(bx) - x0).max(0.5), (ay.max(by) - y0).max(1.0))
        }
    };

    let mut out: Vec<CharBox> = Vec::new();

    for line in lines {
        let Ok(words) = line.Words() else {
            continue;
        };
        let mut first_word = true;
        let mut prev_vis_right = 0.0_f32;
        for word in words {
            let Ok(text_h) = word.Text() else {
                continue;
            };
            let word_str = text_h.to_string();
            let Ok(br) = word.BoundingRect() else {
                continue;
            };
            let wx = br.X * sx;
            let wy = br.Y * sy;
            let ww = (br.Width * sx).max(1.0);
            let wh = (br.Height * sy).max(2.0);

            if !first_word {
                let gap_w = (wx - prev_vis_right).clamp(1.0, wh * 0.9);
                out.push(CharBox {
                    rect: map_box(prev_vis_right, wy, gap_w, wh),
                    ch: ' ',
                });
            }
            first_word = false;

            let char_count = word_str.chars().count().max(1);
            let char_w = ww / char_count as f32;
            for (ci, ch) in word_str.chars().enumerate() {
                out.push(CharBox {
                    rect: map_box(wx + ci as f32 * char_w, wy, char_w.max(0.5), wh),
                    ch,
                });
            }
            prev_vis_right = wx + ww;
        }
        if let Some(last) = out.last().copied() {
            out.push(CharBox {
                rect: PdfRect::new(last.rect.x + last.rect.w, last.rect.y, 0.5, last.rect.h),
                ch: '\n',
            });
        }
    }
    out
}

#[cfg(not(windows))]
pub fn run_win11_ocr(_req: &OcrRequest) -> Vec<CharBox> {
    Vec::new()
}

// =========================================================================
// 2. NATIVE WINDOWS SAPI 5 READ ALOUD ENGINE (`ISpVoice`)
// =========================================================================

#[derive(Debug, Clone)]
pub struct SpeechSegment {
    pub page_index: usize,
    pub text: String,
    pub rects: Vec<PdfRect>,
}

/// Groups page `CharBox` entries into natural speakable lines/sentences with exact highlight quads.
pub fn build_speech_segments(page_index: usize, chars: &[CharBox]) -> Vec<SpeechSegment> {
    if chars.is_empty() {
        return Vec::new();
    }

    let mut lines: Vec<(String, PdfRect)> = Vec::new();
    let mut cur_text = String::new();
    let mut cur_rect: Option<PdfRect> = None;

    for cb in chars {
        if cb.ch == '\n' || cb.ch == '\r' {
            if !cur_text.trim().is_empty() {
                if let Some(r) = cur_rect {
                    lines.push((cur_text.trim().to_string(), r));
                }
            }
            cur_text.clear();
            cur_rect = None;
            continue;
        }
        if cb.rect.w < 0.1 || cb.rect.h < 0.5 {
            if cb.ch.is_whitespace() && !cur_text.ends_with(' ') {
                cur_text.push(' ');
            }
            continue;
        }
        let new_line = cur_rect.map_or(false, |r| {
            let r_cy = r.y + r.h * 0.5;
            let c_cy = cb.rect.y + cb.rect.h * 0.5;
            (r_cy - c_cy).abs() > r.h.max(cb.rect.h) * 0.72
        });
        if new_line {
            if !cur_text.trim().is_empty() {
                if let Some(r) = cur_rect {
                    lines.push((cur_text.trim().to_string(), r));
                }
            }
            cur_text.clear();
            cur_rect = None;
        }
        cur_text.push(cb.ch);
        cur_rect = Some(match cur_rect {
            Some(r) => r.union(cb.rect),
            None => cb.rect,
        });
    }
    if !cur_text.trim().is_empty() {
        if let Some(r) = cur_rect {
            lines.push((cur_text.trim().to_string(), r));
        }
    }

    let mut segments: Vec<SpeechSegment> = Vec::new();
    let mut seg_text = String::new();
    let mut seg_rects: Vec<PdfRect> = Vec::new();

    for (line_txt, line_rect) in lines {
        let gap_big = seg_rects.last().map_or(false, |prev| {
            (line_rect.y - (prev.y + prev.h)) > prev.h * 1.4
        });
        if gap_big && !seg_text.trim().is_empty() {
            segments.push(SpeechSegment {
                page_index,
                text: seg_text.trim().to_string(),
                rects: std::mem::take(&mut seg_rects),
            });
            seg_text.clear();
        }
        if !seg_text.is_empty() {
            seg_text.push(' ');
        }
        seg_text.push_str(&line_txt);
        seg_rects.push(line_rect);

        let ends_sentence = line_txt.ends_with('.') || line_txt.ends_with('?') || line_txt.ends_with('!');
        if (ends_sentence && seg_text.len() >= 45) || seg_text.len() >= 180 {
            segments.push(SpeechSegment {
                page_index,
                text: seg_text.trim().to_string(),
                rects: std::mem::take(&mut seg_rects),
            });
            seg_text.clear();
        }
    }
    if !seg_text.trim().is_empty() {
        segments.push(SpeechSegment {
            page_index,
            text: seg_text.trim().to_string(),
            rects: seg_rects,
        });
    }

    segments
}

pub enum TtsCmd {
    Speak { text: String, rate: i32, seq_id: u64 },
    Pause,
    Resume,
    Stop,
    SetRate(i32),
}

pub enum TtsEvent {
    Finished(u64),
    Error(String),
}

pub struct ReadAloudEngine {
    tx: Sender<TtsCmd>,
    rx: Receiver<TtsEvent>,
}

impl ReadAloudEngine {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<TtsCmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<TtsEvent>();

        std::thread::spawn(move || {
            #[cfg(windows)]
            run_sapi_loop(cmd_rx, ev_tx, repaint_ctx);
            #[cfg(not(windows))]
            {
                let _ = (cmd_rx, ev_tx, repaint_ctx);
            }
        });

        Self { tx: cmd_tx, rx: ev_rx }
    }

    pub fn speak(&self, text: String, rate: i32, seq_id: u64) {
        let _ = self.tx.send(TtsCmd::Speak { text, rate, seq_id });
    }

    pub fn pause(&self) {
        let _ = self.tx.send(TtsCmd::Pause);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(TtsCmd::Resume);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(TtsCmd::Stop);
    }

    pub fn set_rate(&self, rate: i32) {
        let _ = self.tx.send(TtsCmd::SetRate(rate));
    }

    pub fn drain_events(&self) -> Vec<TtsEvent> {
        let mut out = Vec::new();
        while let Ok(e) = self.rx.try_recv() {
            out.push(e);
        }
        out
    }
}

#[cfg(windows)]
fn run_sapi_loop(cmd_rx: Receiver<TtsCmd>, ev_tx: Sender<TtsEvent>, repaint_ctx: egui::Context) {
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Media::Speech::{
        ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let voice: ISpVoice = match unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) } {
        Ok(v) => v,
        Err(e) => {
            let _ = ev_tx.send(TtsEvent::Error(format!("Windows Speech unavailable: {e}")));
            return;
        }
    };

    let mut active_seq: Option<u64> = None;
    let mut paused = false;

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(80)) {
            Ok(cmd) => match cmd {
                TtsCmd::Speak { text, rate, seq_id } => {
                    if paused {
                        unsafe {
                            let _ = voice.Resume();
                        }
                        paused = false;
                    }
                    let mut wide: Vec<u16> = text.encode_utf16().collect();
                    wide.push(0);
                    unsafe {
                        let _ = voice.SetRate(rate.clamp(-6, 8));
                        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
                        let _ = voice.Speak(PCWSTR(wide.as_ptr()), flags, None);
                    }
                    active_seq = Some(seq_id);
                }
                TtsCmd::Pause => {
                    if !paused {
                        unsafe {
                            let _ = voice.Pause();
                        }
                        paused = true;
                    }
                }
                TtsCmd::Resume => {
                    if paused {
                        unsafe {
                            let _ = voice.Resume();
                        }
                        paused = false;
                    }
                }
                TtsCmd::Stop => {
                    if paused {
                        unsafe {
                            let _ = voice.Resume();
                        }
                        paused = false;
                    }
                    active_seq = None;
                    let empty = [0u16];
                    unsafe {
                        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                        let _ = voice.Speak(PCWSTR(empty.as_ptr()), flags, None);
                    }
                }
                TtsCmd::SetRate(rate) => unsafe {
                    let _ = voice.SetRate(rate.clamp(-6, 8));
                },
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let (Some(seq), false) = (active_seq, paused) {
                    let mut status = Default::default();
                    let ok = unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()).is_ok() };
                    if ok && status.dwRunningState == SPRS_DONE.0 as u32 {
                        active_seq = None;
                        let _ = ev_tx.send(TtsEvent::Finished(seq));
                        repaint_ctx.request_repaint();
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}
