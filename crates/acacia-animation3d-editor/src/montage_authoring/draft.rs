use std::path::PathBuf;

use acacia_core::AssetId;

use crate::authoring_draft::{AssetDraft, DraftDocument, finite_non_negative_time};

use super::preview::{MontagePlayer, MontagePreviewAction, MontagePreviewRequest};
use super::{MontageAuthoringError, MontageDescriptor, MontageDocument, MontagePreviewSnapshot};

impl DraftDocument for MontageDocument {
    fn source_bytes(&self) -> &[u8] {
        Self::source_bytes(self)
    }
}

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
    draft: AssetDraft<MontageDocument>,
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
            draft: AssetDraft::new(asset_id, path, document),
            validation: Err(unchecked.clone()),
            time: 0.0,
            requests: Vec::new(),
            player: None,
            preview_revision: 0,
            preview: Err(unchecked),
        }
    }

    pub fn asset_id(&self) -> AssetId {
        self.draft.asset_id()
    }

    pub fn source_path(&self) -> &std::path::Path {
        self.draft.source_path()
    }

    pub fn saved_bytes(&self) -> &[u8] {
        self.draft.saved_bytes()
    }

    pub fn document(&self) -> &MontageDocument {
        self.draft.document()
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.is_dirty()
    }

    pub fn snapshot(&self) -> MontageEditorSnapshot {
        MontageEditorSnapshot {
            asset_id: self.draft.asset_id(),
            source_path: self.draft.source_path().to_path_buf(),
            source_sha256: self.draft.source_sha256(),
            revision: self.draft.revision(),
            descriptor: self.draft.document().descriptor().clone(),
            dirty: self.draft.is_dirty(),
            can_undo: self.draft.can_undo(),
            can_redo: self.draft.can_redo(),
            validation: self.validation.clone(),
            preview: self.preview.clone(),
        }
    }

    pub fn replace_draft(&mut self, document: MontageDocument) -> bool {
        self.draft.replace_draft(document)
    }

    pub fn undo(&mut self) -> bool {
        self.draft.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.draft.redo()
    }

    /// Called only after source and import publication both succeeded.
    pub fn mark_applied(&mut self) {
        self.draft.mark_applied();
    }

    /// Replace a whole source from disk, keeping what the preview is looking at.
    pub fn reload(&mut self, path: PathBuf, document: MontageDocument) {
        let unchecked = "The clips have not been validated.".to_owned();
        self.draft.reset_keeping_revision(path, document);
        self.validation = Err(unchecked.clone());
        self.player = None;
        self.preview = Err(unchecked);
    }

    /// Whether the current draft compiles and plays, and the player that plays it.
    pub fn set_checked(&mut self, player: Result<MontagePlayer, MontageAuthoringError>) {
        self.draft.bump_revision();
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
        self.time = finite_non_negative_time(time);
        self.show();
        Ok(())
    }

    /// Ask the playback for something at the current time. A request is part of
    /// a line of events: asking earlier than an old request replaces it.
    pub fn request_preview(&mut self, action: MontagePreviewAction) -> Result<(), MontageAuthoringError> {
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
        Err(MontageAuthoringError::MontageSource(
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
