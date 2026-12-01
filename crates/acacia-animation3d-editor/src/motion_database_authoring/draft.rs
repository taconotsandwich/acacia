use std::path::PathBuf;

use acacia_core::AssetId;

use crate::authoring_draft::{AssetDraft, DraftDocument, finite_non_negative_time};

use super::preview::{MotionDatabasePlayer, MotionDatabasePreviewSnapshot, MotionSearchSettings};
use super::{
    MotionDatabaseAuthoringError, MotionDatabaseDiagnostic, MotionDatabaseDocument, MotionDatabaseSource,
    MotionDatabaseSubject,
};

impl DraftDocument for MotionDatabaseDocument {
    fn source_bytes(&self) -> &[u8] {
        Self::source_bytes(self)
    }
}

/// A bone of the database's skeleton, as a pose bone row can name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionDatabaseBone {
    pub name: String,
    pub depth: usize,
}

/// What the assets a draft names say about it: what stops it from baking and,
/// when nothing does, the player for what it baked to.
#[derive(Debug, Default)]
pub struct MotionDatabaseCheck {
    pub diagnostics: Vec<MotionDatabaseDiagnostic>,
    pub bones: Vec<MotionDatabaseBone>,
    pub player: Option<MotionDatabasePlayer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MotionDatabaseEditorSnapshot {
    pub asset_id: AssetId,
    pub source_path: PathBuf,
    pub source_sha256: String,
    pub revision: u64,
    pub source: MotionDatabaseSource,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub diagnostics: Vec<MotionDatabaseDiagnostic>,
    pub bones: Vec<MotionDatabaseBone>,
    pub settings: MotionSearchSettings,
    pub preview: Result<MotionDatabasePreviewSnapshot, String>,
}

/// Owns an unapplied draft and its preview independently of asset-browser
/// selection. The preview's time and search settings outlive a rebuild, so an
/// edit shows its effect at the moment being looked at.
#[derive(Debug)]
pub struct MotionDatabaseEditorSession {
    draft: AssetDraft<MotionDatabaseDocument>,
    diagnostics: Vec<MotionDatabaseDiagnostic>,
    bones: Vec<MotionDatabaseBone>,
    settings: MotionSearchSettings,
    time: f32,
    player: Option<MotionDatabasePlayer>,
    preview_revision: u64,
    preview: Result<MotionDatabasePreviewSnapshot, String>,
}

impl MotionDatabaseEditorSession {
    pub fn new(asset_id: AssetId, path: PathBuf, document: MotionDatabaseDocument) -> Self {
        Self {
            draft: AssetDraft::new(asset_id, path, document),
            diagnostics: Vec::new(),
            bones: Vec::new(),
            settings: MotionSearchSettings::default(),
            time: 0.0,
            player: None,
            preview_revision: 0,
            preview: Err("The draft has not been checked.".into()),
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

    pub fn document(&self) -> &MotionDatabaseDocument {
        self.draft.document()
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.is_dirty()
    }

    pub fn snapshot(&self) -> MotionDatabaseEditorSnapshot {
        MotionDatabaseEditorSnapshot {
            asset_id: self.draft.asset_id(),
            source_path: self.draft.source_path().to_path_buf(),
            source_sha256: self.draft.source_sha256(),
            revision: self.draft.revision(),
            source: self.draft.document().source().clone(),
            dirty: self.draft.is_dirty(),
            can_undo: self.draft.can_undo(),
            can_redo: self.draft.can_redo(),
            diagnostics: self.diagnostics.clone(),
            bones: self.bones.clone(),
            settings: self.settings.clone(),
            preview: self.preview.clone(),
        }
    }

    pub fn replace_draft(&mut self, document: MotionDatabaseDocument) -> bool {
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
    pub fn reload(&mut self, path: PathBuf, document: MotionDatabaseDocument) {
        self.draft.reset_keeping_revision(path, document);
        self.diagnostics.clear();
        self.bones.clear();
        self.player = None;
        self.preview = Err("The draft has not been checked.".into());
    }

    /// What the current draft bakes to, or why it cannot be asked.
    pub fn set_checked(&mut self, check: Result<MotionDatabaseCheck, MotionDatabaseAuthoringError>) {
        self.draft.bump_revision();
        let check = check.unwrap_or_else(|error| MotionDatabaseCheck {
            diagnostics: vec![MotionDatabaseDiagnostic {
                subject: MotionDatabaseSubject::Config,
                message: error.to_string(),
            }],
            ..MotionDatabaseCheck::default()
        });
        self.diagnostics = check.diagnostics;
        self.bones = check.bones;
        self.player = check.player;
        match self.diagnostics.first() {
            Some(problem) => self.preview = Err(problem.message.clone()),
            None => self.show(),
        }
    }

    pub fn scrub_preview(&mut self, time: f32) -> Result<(), MotionDatabaseAuthoringError> {
        self.require_player()?;
        self.time = finite_non_negative_time(time);
        self.show();
        Ok(())
    }

    /// Search settings belong to the graph node that plays a database, so the
    /// ones tried here stay with the preview and are not saved.
    pub fn set_settings(&mut self, settings: MotionSearchSettings) -> Result<bool, MotionDatabaseAuthoringError> {
        settings
            .validate()
            .map_err(MotionDatabaseAuthoringError::Incompatible)?;
        if settings == self.settings {
            return Ok(false);
        }
        self.settings = settings;
        self.show();
        Ok(true)
    }

    fn require_player(&self) -> Result<(), MotionDatabaseAuthoringError> {
        if self.player.is_some() {
            return Ok(());
        }
        Err(MotionDatabaseAuthoringError::Incompatible(
            self.preview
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
        let snapshot = player.show(self.time, &self.settings, self.preview_revision);
        self.time = snapshot.time;
        self.preview = Ok(snapshot);
    }
}
