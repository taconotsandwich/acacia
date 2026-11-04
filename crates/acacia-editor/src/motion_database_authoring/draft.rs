use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use super::preview::{MotionDatabasePlayer, MotionDatabasePreviewSnapshot, MotionSearchSettings};
use super::{
    MotionDatabaseAuthoringError, MotionDatabaseDiagnostic, MotionDatabaseDocument,
    MotionDatabaseSource, MotionDatabaseSubject,
};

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
    asset_id: AssetId,
    source_path: PathBuf,
    saved: MotionDatabaseDocument,
    document: MotionDatabaseDocument,
    undo: Vec<MotionDatabaseDocument>,
    redo: Vec<MotionDatabaseDocument>,
    revision: u64,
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
            asset_id,
            source_path: path,
            saved: document.clone(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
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
        self.asset_id
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn saved_bytes(&self) -> &[u8] {
        self.saved.source_bytes()
    }

    pub fn document(&self) -> &MotionDatabaseDocument {
        &self.document
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_bytes() != self.document.source_bytes()
    }

    pub fn snapshot(&self) -> MotionDatabaseEditorSnapshot {
        MotionDatabaseEditorSnapshot {
            asset_id: self.asset_id,
            source_path: self.source_path.clone(),
            source_sha256: acacia_asset::hash_bytes(self.document.source_bytes()).to_string(),
            revision: self.revision,
            source: self.document.source().clone(),
            dirty: self.is_dirty(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            diagnostics: self.diagnostics.clone(),
            bones: self.bones.clone(),
            settings: self.settings.clone(),
            preview: self.preview.clone(),
        }
    }

    pub fn replace_draft(&mut self, document: MotionDatabaseDocument) -> bool {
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
    pub fn reload(&mut self, path: PathBuf, document: MotionDatabaseDocument) {
        *self = Self {
            settings: self.settings.clone(),
            time: self.time,
            revision: self.revision,
            preview_revision: self.preview_revision,
            ..Self::new(self.asset_id, path, document)
        };
    }

    /// What the current draft bakes to, or why it cannot be asked.
    pub fn set_checked(
        &mut self,
        check: Result<MotionDatabaseCheck, MotionDatabaseAuthoringError>,
    ) {
        self.revision = self.revision.saturating_add(1);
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
        self.time = if time.is_finite() { time.max(0.0) } else { 0.0 };
        self.show();
        Ok(())
    }

    /// Search settings belong to the graph node that plays a database, so the
    /// ones tried here stay with the preview and are not saved.
    pub fn set_settings(
        &mut self,
        settings: MotionSearchSettings,
    ) -> Result<bool, MotionDatabaseAuthoringError> {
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
