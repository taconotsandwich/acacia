//! Shared draft document buffer (`saved`, active `document`, `undo`/`redo`,
//! and revision tracking) for animation3d authoring previews.

use std::path::{Path, PathBuf};

use acacia_core::AssetId;

/// Document stored inside an [`AssetDraft`].
pub trait DraftDocument: Clone {
    fn source_bytes(&self) -> &[u8];
}

/// Shared draft buffer (`saved`, active `document`, `undo`/`redo`, `revision`)
/// held by animation3d authoring preview sessions.
#[derive(Debug)]
pub struct AssetDraft<D> {
    asset_id: AssetId,
    source_path: PathBuf,
    saved: D,
    document: D,
    undo: Vec<D>,
    redo: Vec<D>,
    revision: u64,
}

impl<D: DraftDocument> AssetDraft<D> {
    pub fn new(asset_id: AssetId, source_path: PathBuf, document: D) -> Self {
        Self {
            asset_id,
            source_path,
            saved: document.clone(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
        }
    }

    pub fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn saved_bytes(&self) -> &[u8] {
        self.saved.source_bytes()
    }

    pub fn saved(&self) -> &D {
        &self.saved
    }

    pub fn document(&self) -> &D {
        &self.document
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_bytes() != self.document.source_bytes()
    }

    pub fn source_sha256(&self) -> String {
        acacia_asset::hash_bytes(self.document.source_bytes()).to_string()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn replace_draft(&mut self, document: D) -> bool {
        if document.source_bytes() == self.document.source_bytes() {
            return false;
        }
        self.undo.push(std::mem::replace(&mut self.document, document));
        self.redo.clear();
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.document, previous));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.document, next));
        true
    }

    /// Called only after source and import publication both succeeded.
    pub fn mark_applied(&mut self) {
        self.saved = self.document.clone();
        self.undo.clear();
        self.redo.clear();
    }

    /// Replaces `source_path`, `saved`, and `document` on disk reload while
    /// preserving the draft revision counter.
    pub fn reset_keeping_revision(&mut self, source_path: PathBuf, document: D) {
        self.source_path = source_path;
        self.saved = document.clone();
        self.document = document;
        self.undo.clear();
        self.redo.clear();
    }
}

/// Normalizes a scrub preview timestamp to finite, non-negative seconds.
pub fn finite_non_negative_time(time: f32) -> f32 {
    if time.is_finite() { time.max(0.0) } else { 0.0 }
}
