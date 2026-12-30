//! Lightweight Live-File Recent Library, Virtual Folders, Session Restore & Crash-Safe Recovery!
//!
//! Virtual Folders organize your opened/recent PDFs purely inside Rust PDF Reader's library —
//! your actual live PDF files on disk are NEVER moved, copied, or altered!

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{imageops::FilterType, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::models::{Annotation, AppPrefs, BookmarkEntry, ContextMenuConfig, Rgba, ZoomFitMode};

/// Virtual organizational folder on the Home screen (does NOT move files on disk!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryFolder {
    pub id: String,
    pub name: String,
    #[serde(default = "default_folder_color")]
    pub color: Rgba,
}

fn default_folder_color() -> Rgba {
    Rgba::TEAL_INK
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryEntry {
    pub id: String,
    pub path: String,
    pub title: String,
    pub page_count: usize,
    pub file_bytes: u64,
    pub modified_secs: u64,
    pub last_page: usize,
    pub pinned: bool,
    pub has_cover: bool,
    /// Optional virtual folder assignment (`LibraryFolder.id`).
    pub folder_id: Option<String>,
    #[serde(skip)]
    pub exists_on_disk: bool,
}

impl Default for LibraryEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            path: String::new(),
            title: String::new(),
            page_count: 0,
            file_bytes: 0,
            modified_secs: 0,
            last_page: 0,
            pinned: false,
            has_cover: false,
            folder_id: None,
            exists_on_disk: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LibraryManifest {
    #[serde(default)]
    pub folders: Vec<LibraryFolder>,
    #[serde(default)]
    pub entries: Vec<LibraryEntry>,
}

/// Persisted open-tab session so Rust PDF Reader restores your exact books, pages & zoom on launch!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTabState {
    pub path: String,
    pub page: usize,
    pub zoom_percent: u32,
    pub fit_mode: ZoomFitMode,
    pub rotation: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionState {
    pub tabs: Vec<SessionTabState>,
    pub active_tab: usize,
    pub on_home: bool,
    pub split_tab: Option<usize>,
}

/// Crash-safe background snapshot of unsaved annotations for a live PDF.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySnapshot {
    pub path: String,
    pub saved_at_secs: u64,
    pub annotations: Vec<Annotation>,
}

pub struct LibraryStore {
    root_dir: PathBuf,
    pub folders: Vec<LibraryFolder>,
    pub entries: Vec<LibraryEntry>,
}

impl LibraryStore {
    pub fn open_default() -> Self {
        let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        Self::open_in(base.join("PdfReaderRust"))
    }

    pub fn open_in(root_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(root_dir.join("covers"));
        let _ = fs::create_dir_all(root_dir.join("recovery"));
        let legacy_cache = root_dir.join("cache");
        if legacy_cache.exists() {
            let _ = fs::remove_dir_all(&legacy_cache);
        }
        let mut store = Self {
            root_dir,
            folders: Vec::new(),
            entries: Vec::new(),
        };
        store.load_manifest();
        store.refresh_live_metadata();
        store
    }

    pub fn welcome_pdf_path(&self) -> PathBuf {
        self.root_dir.join("Rust PDF Reader Guide.pdf")
    }

    fn manifest_path(&self) -> PathBuf {
        self.root_dir.join("library.json")
    }

    fn session_path(&self) -> PathBuf {
        self.root_dir.join("session.json")
    }

    fn context_menu_path(&self) -> PathBuf {
        self.root_dir.join("context_menu.json")
    }

    fn prefs_path(&self) -> PathBuf {
        self.root_dir.join("prefs.json")
    }

    pub fn cover_path(&self, id: &str) -> PathBuf {
        self.root_dir.join("covers").join(format!("{id}.png"))
    }

    fn recovery_path(&self, id: &str) -> PathBuf {
        self.root_dir.join("recovery").join(format!("{id}.json"))
    }

    fn custom_toc_path(&self, id: &str) -> PathBuf {
        self.root_dir.join(format!("toc_{id}.json"))
    }

    pub fn doc_id(path: &str) -> String {
        let norm = path.trim().to_lowercase();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in norm.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("{h:016x}")
    }

    pub fn load_manifest(&mut self) {
        if let Ok(text) = fs::read_to_string(self.manifest_path()) {
            if let Ok(m) = serde_json::from_str::<LibraryManifest>(&text) {
                self.folders = m.folders;
                self.entries = m.entries;
            }
        }
    }

    pub fn save_manifest(&self) {
        let _ = fs::create_dir_all(&self.root_dir);
        let m = LibraryManifest {
            folders: self.folders.clone(),
            entries: self.entries.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&m) {
            let _ = fs::write(self.manifest_path(), json);
        }
    }

    // ---- Virtual Folder Management (organizes Home cards without moving files on disk!) ----

    pub fn create_folder(&mut self, name: &str, color: Rgba) -> Option<String> {
        let clean = name.trim();
        if clean.is_empty() {
            return None;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = Self::doc_id(&format!("folder_{clean}_{now}"));
        self.folders.push(LibraryFolder {
            id: id.clone(),
            name: clean.to_string(),
            color,
        });
        self.save_manifest();
        Some(id)
    }

    pub fn rename_folder(&mut self, folder_id: &str, new_name: &str) {
        let clean = new_name.trim();
        if clean.is_empty() {
            return;
        }
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == folder_id) {
            f.name = clean.to_string();
            self.save_manifest();
        }
    }

    pub fn delete_folder(&mut self, folder_id: &str) {
        self.folders.retain(|f| f.id != folder_id);
        for e in &mut self.entries {
            if e.folder_id.as_deref() == Some(folder_id) {
                e.folder_id = None;
            }
        }
        self.save_manifest();
    }

    pub fn set_entry_folder(&mut self, entry_id: &str, folder_id: Option<String>) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == entry_id) {
            e.folder_id = folder_id;
            self.save_manifest();
        }
    }

    pub fn folder_name(&self, folder_id: Option<&str>) -> Option<&str> {
        let fid = folder_id?;
        self.folders.iter().find(|f| f.id == fid).map(|f| f.name.as_str())
    }

    pub fn folder_color(&self, folder_id: Option<&str>) -> Option<Rgba> {
        let fid = folder_id?;
        self.folders.iter().find(|f| f.id == fid).map(|f| f.color)
    }

    // ---- Session Restore & Crash-Safe Recovery ----

    pub fn load_session(&self) -> SessionState {
        fs::read_to_string(self.session_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_session(&self, session: &SessionState) {
        let _ = fs::create_dir_all(&self.root_dir);
        if let Ok(json) = serde_json::to_string_pretty(session) {
            let _ = fs::write(self.session_path(), json);
        }
    }

    pub fn save_recovery_snapshot(&self, path: &str, annotations: &[Annotation]) {
        let id = Self::doc_id(path);
        let rec_path = self.recovery_path(&id);
        let unsaved: Vec<Annotation> = annotations
            .iter()
            .filter(|a| a.is_new || a.is_modified || a.is_deleted)
            .cloned()
            .collect();
        if unsaved.is_empty() {
            let _ = fs::remove_file(rec_path);
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let snap = RecoverySnapshot {
            path: path.to_string(),
            saved_at_secs: now,
            annotations: unsaved,
        };
        let _ = fs::create_dir_all(self.root_dir.join("recovery"));
        if let Ok(json) = serde_json::to_string(&snap) {
            let _ = fs::write(rec_path, json);
        }
    }

    pub fn load_recovery_snapshot(&self, path: &str) -> Option<RecoverySnapshot> {
        let id = Self::doc_id(path);
        fs::read_to_string(self.recovery_path(&id))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
    }

    pub fn clear_recovery_snapshot(&self, path: &str) {
        let id = Self::doc_id(path);
        let _ = fs::remove_file(self.recovery_path(&id));
    }

    /// Queries the live OS filesystem for every recent PDF entry (size, mtime, existence).
    pub fn refresh_live_metadata(&mut self) {
        let covers_dir = self.root_dir.join("covers");
        for e in &mut self.entries {
            let p = Path::new(&e.path);
            match fs::metadata(p) {
                Ok(m) => {
                    e.exists_on_disk = true;
                    e.file_bytes = m.len();
                    e.modified_secs = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                }
                Err(_) => {
                    e.exists_on_disk = false;
                }
            }
            e.has_cover = covers_dir.join(format!("{}.png", e.id)).exists();
        }
    }

    pub fn load_context_menu(&self) -> ContextMenuConfig {
        fs::read_to_string(self.context_menu_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_context_menu(&self, cfg: &ContextMenuConfig) {
        let _ = fs::create_dir_all(&self.root_dir);
        if let Ok(json) = serde_json::to_string_pretty(cfg) {
            let _ = fs::write(self.context_menu_path(), json);
        }
    }

    pub fn load_prefs(&self) -> AppPrefs {
        fs::read_to_string(self.prefs_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save_prefs(&self, prefs: &AppPrefs) {
        let _ = fs::create_dir_all(&self.root_dir);
        if let Ok(json) = serde_json::to_string_pretty(prefs) {
            let _ = fs::write(self.prefs_path(), json);
        }
    }

    pub fn load_custom_toc(&self, path: &str) -> Option<Vec<BookmarkEntry>> {
        let id = Self::doc_id(path);
        fs::read_to_string(self.custom_toc_path(&id))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
    }

    pub fn save_custom_toc(&self, path: &str, bookmarks: &[BookmarkEntry]) {
        let id = Self::doc_id(path);
        let _ = fs::create_dir_all(&self.root_dir);
        if let Ok(json) = serde_json::to_string_pretty(bookmarks) {
            let _ = fs::write(self.custom_toc_path(&id), json);
        }
    }

    /// Saves a compact 240px cover PNG from an already-rendered Page 0 live bitmap (zero extra PDF open!).
    pub fn save_cover_from_rgba(&mut self, path: &str, width: u32, height: u32, rgba: &[u8]) {
        let id = Self::doc_id(path);
        let cover_path = self.cover_path(&id);
        if let Some(img) = RgbaImage::from_raw(width, height, rgba.to_vec()) {
            let target_w = 240u32.min(width.max(1));
            let target_h = ((height as f32) * (target_w as f32 / width.max(1) as f32))
                .round()
                .max(1.0) as u32;
            let resized = image::imageops::resize(&img, target_w, target_h, FilterType::Triangle);
            let _ = fs::create_dir_all(self.root_dir.join("covers"));
            if resized.save_with_format(&cover_path, ImageFormat::Png).is_ok() {
                if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
                    e.has_cover = true;
                }
            }
        }
    }

    pub fn upsert_opened(&mut self, path: &Path, title: &str, page_count: usize, file_bytes: u64) {
        let path_str = path.to_string_lossy().to_string();
        let id = Self::doc_id(&path_str);
        let (_, modified_secs) = file_fingerprint(path);
        let existing_idx = self.entries.iter().position(|e| e.id == id);
        let mut entry = if let Some(idx) = existing_idx {
            self.entries.remove(idx)
        } else {
            LibraryEntry {
                id: id.clone(),
                path: path_str,
                title: title.to_string(),
                page_count,
                file_bytes,
                modified_secs,
                last_page: 0,
                pinned: false,
                has_cover: self.cover_path(&id).exists(),
                folder_id: None,
                exists_on_disk: true,
            }
        };
        entry.title = title.to_string();
        entry.page_count = page_count;
        entry.file_bytes = file_bytes;
        entry.modified_secs = modified_secs;
        entry.exists_on_disk = true;
        self.entries.insert(0, entry);
        self.sort_entries();
        self.save_manifest();
    }

    pub fn update_last_page(&mut self, path: &str, last_page: usize) {
        let id = Self::doc_id(path);
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            if e.last_page != last_page {
                e.last_page = last_page;
                self.save_manifest();
            }
        }
    }

    pub fn last_page_for(&self, path: &str) -> usize {
        let id = Self::doc_id(path);
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.last_page)
            .unwrap_or(0)
    }

    pub fn toggle_pin(&mut self, id: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.pinned = !e.pinned;
        }
        self.sort_entries();
        self.save_manifest();
    }

    pub fn remove_entry(&mut self, id: &str) {
        self.entries.retain(|e| e.id != id);
        let _ = fs::remove_file(self.cover_path(id));
        self.save_manifest();
    }

    /// Clears unpinned, unfiled recent entries (keeps pinned & folder-organized PDFs safe!).
    pub fn clear_recent(&mut self) {
        let removed_ids: Vec<String> = self
            .entries
            .iter()
            .filter(|e| !e.pinned && e.folder_id.is_none())
            .map(|e| e.id.clone())
            .collect();
        for id in removed_ids {
            let _ = fs::remove_file(self.cover_path(&id));
        }
        self.entries.retain(|e| e.pinned || e.folder_id.is_some());
        self.save_manifest();
    }

    fn sort_entries(&mut self) {
        self.entries.sort_by(|a, b| b.pinned.cmp(&a.pinned));
    }
}

pub fn file_fingerprint(path: &Path) -> (u64, u64) {
    match fs::metadata(path) {
        Ok(m) => {
            let len = m.len();
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (len, modified)
        }
        Err(_) => (0, 0),
    }
}
