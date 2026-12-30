use crate::models::{Annotation, BookmarkEntry};

#[derive(Debug, Clone)]
pub struct UndoSnapshot {
    pub label: String,
    pub annotations: Vec<Annotation>,
    pub bookmarks: Vec<BookmarkEntry>,
}

/// Bounded undo/redo stack covering all annotation, shape, image, deletion, and TOC edits.
#[derive(Debug, Clone)]
pub struct UndoStack {
    past: Vec<UndoSnapshot>,
    future: Vec<UndoSnapshot>,
    max_depth: usize,
}

impl UndoStack {
    pub fn new(max_depth: usize) -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn record(&mut self, label: impl Into<String>, annotations: &[Annotation], bookmarks: &[BookmarkEntry]) {
        self.future.clear();
        if self.past.len() >= self.max_depth {
            self.past.remove(0);
        }
        self.past.push(UndoSnapshot {
            label: label.into(),
            annotations: annotations.to_vec(),
            bookmarks: bookmarks.to_vec(),
        });
    }

    pub fn undo(&mut self, current_annots: &[Annotation], current_bookmarks: &[BookmarkEntry]) -> Option<UndoSnapshot> {
        let prev = self.past.pop()?;
        self.future.push(UndoSnapshot {
            label: prev.label.clone(),
            annotations: current_annots.to_vec(),
            bookmarks: current_bookmarks.to_vec(),
        });
        Some(prev)
    }

    pub fn redo(&mut self, current_annots: &[Annotation], current_bookmarks: &[BookmarkEntry]) -> Option<UndoSnapshot> {
        let next = self.future.pop()?;
        self.past.push(UndoSnapshot {
            label: next.label.clone(),
            annotations: current_annots.to_vec(),
            bookmarks: current_bookmarks.to_vec(),
        });
        Some(next)
    }
}
