use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use super::preview::{MontagePlayer, MontagePreviewAction, MontagePreviewRequest};
use super::{MontageAuthoringError, MontageDescriptor, MontageDocument, MontagePreviewSnapshot};

#[derive(Debug, Clone, PartialEq)]
pub struct MontageEditorSnapshot {
    pub asset_id: AssetId,
    pub source_path: PathBuf,
    pub source_sha256: String,
    pub revision: u64,
    pub descriptor: MontageDescriptor,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub validation: Result<(), String>,
    pub preview: Result<MontagePreviewSnapshot, String>,
}

/// Owns an unapplied draft and its preview independently of asset-browser
/// selection. The preview's time and requests outlive a rebuild, so an edit
/// shows its effect at the moment being looked at.
#[derive(Debug)]
pub struct MontageEditorSession {
    asset_id: AssetId,
    source_path: PathBuf,
    saved: MontageDocument,
    document: MontageDocument,
    undo: Vec<MontageDocument>,
    redo: Vec<MontageDocument>,
    revision: u64,
    validation: Result<(), String>,
    time: f32,
    requests: Vec<MontagePreviewRequest>,
    player: Option<MontagePlayer>,
    preview_revision: u64,
    preview: Result<MontagePreviewSnapshot, String>,
}

impl MontageEditorSession {
    pub fn new(asset_id: AssetId, path: PathBuf, document: MontageDocument) -> Self {
        let unchecked = "The clips have not been validated.".to_owned();
        Self {
            asset_id,
            source_path: path,
            saved: document.clone(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            validation: Err(unchecked.clone()),
            time: 0.0,
            requests: Vec::new(),
            player: None,
            preview_revision: 0,
            preview: Err(unchecked),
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

    pub fn document(&self) -> &MontageDocument {
        &self.document
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_bytes() != self.document.source_bytes()
    }

    pub fn snapshot(&self) -> MontageEditorSnapshot {
        MontageEditorSnapshot {
            asset_id: self.asset_id,
            source_path: self.source_path.clone(),
            source_sha256: acacia_asset::hash_bytes(self.document.source_bytes()).to_string(),
            revision: self.revision,
            descriptor: self.document.descriptor().clone(),
            dirty: self.is_dirty(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            validation: self.validation.clone(),
            preview: self.preview.clone(),
        }
    }

    pub fn replace_draft(&mut self, document: MontageDocument) -> bool {
        if document.source_bytes() == self.document.source_bytes() {
            return false;
        }
        self.undo
            .push(std::mem::replace(&mut self.document, document));
        self.redo.clear();
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push(std::mem::replace(&mut self.document, previous));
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

    /// Replace a whole source from disk, keeping what the preview is looking at.
    pub fn reload(&mut self, path: PathBuf, document: MontageDocument) {
        *self = Self {
            time: self.time,
            requests: std::mem::take(&mut self.requests),
            revision: self.revision,
            preview_revision: self.preview_revision,
            ..Self::new(self.asset_id, path, document)
        };
    }

    /// Whether the current draft compiles and plays, and the player that plays it.
    pub fn set_checked(&mut self, player: Result<MontagePlayer, MontageAuthoringError>) {
        self.revision = self.revision.saturating_add(1);
        match player {
            Ok(player) => {
                self.validation = Ok(());
                self.player = Some(player);
                self.show();
            }
            Err(error) => {
                let error = error.to_string();
                self.validation = Err(error.clone());
                self.player = None;
                self.preview = Err(error);
            }
        }
    }

    pub fn scrub_preview(&mut self, time: f32) -> Result<(), MontageAuthoringError> {
        self.require_player()?;
        self.time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        self.show();
        Ok(())
    }

    /// Ask the playback for something at the current time. A request is part of
    /// a line of events: asking earlier than an old request replaces it.
    pub fn request_preview(
        &mut self,
        action: MontagePreviewAction,
    ) -> Result<(), MontageAuthoringError> {
        self.require_player()?;
        let time = self.time;
        self.requests.retain(|request| request.time <= time);
        self.requests.push(MontagePreviewRequest { time, action });
        self.show();
        Ok(())
    }

    pub fn restart_preview(&mut self) -> Result<(), MontageAuthoringError> {
        self.require_player()?;
        self.time = 0.0;
        self.requests.clear();
        self.show();
        Ok(())
    }

    fn require_player(&self) -> Result<(), MontageAuthoringError> {
        if self.player.is_some() {
            return Ok(());
        }
        Err(MontageAuthoringError::Source(
            self.validation
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "The draft cannot be previewed.".to_owned()),
        ))
    }

    fn show(&mut self) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        self.preview_revision = self.preview_revision.saturating_add(1);
        let snapshot = player.show(self.time, &self.requests, self.preview_revision);
        self.time = snapshot.time;
        self.preview = Ok(snapshot);
    }
}
