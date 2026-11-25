use std::path::{Path, PathBuf};

use acacia_animation3d::retarget::RetargetMapDescriptor;
use acacia_core::AssetId;

use super::preview::RetargetPreviewState;
use super::{
    RetargetAuthoringError, RetargetMapDocument, RetargetMotionPreview, RetargetPreviewSnapshot,
};
use acacia_editor::state::SkeletonPoseView;

#[derive(Debug, Clone, PartialEq)]
pub struct RetargetEditorSnapshot {
    pub asset_id: AssetId,
    pub source_path: PathBuf,
    pub source_sha256: String,
    pub revision: u64,
    pub descriptor: RetargetMapDescriptor,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub validation: Result<(), String>,
    /// Whether the map's last import still binds the skeletons it was built from.
    pub source_skeleton: Option<SkeletonPoseView>,
    pub target_skeleton: Option<SkeletonPoseView>,
    pub preview: Option<RetargetPreviewSnapshot>,
}

impl RetargetEditorSnapshot {
    /// Inspect validated imported rest poses without requiring an animation clip.
    pub fn rest_pose_preview(&self) -> Option<super::RetargetPosePreview> {
        let frame = |pose: &SkeletonPoseView| super::RetargetPoseFrame {
            parents: pose.bones.iter().map(|bone| bone.parent).collect(),
            model_matrices: pose.bones.iter().map(|bone| bone.rest_model).collect(),
        };
        Some(super::RetargetPosePreview::from_frames(
            frame(self.source_skeleton.as_ref()?),
            frame(self.target_skeleton.as_ref()?),
        ))
    }
}

/// Owns an unapplied draft independently of asset-browser selection.
#[derive(Debug)]
pub struct RetargetEditorSession {
    asset_id: AssetId,
    source_path: PathBuf,
    saved: RetargetMapDocument,
    document: RetargetMapDocument,
    undo: Vec<RetargetMapDocument>,
    redo: Vec<RetargetMapDocument>,
    revision: u64,
    validation: Result<(), String>,
    source_skeleton: Option<SkeletonPoseView>,
    target_skeleton: Option<SkeletonPoseView>,
    preview: Option<RetargetPreviewState>,
}

impl RetargetEditorSession {
    pub fn new(asset_id: AssetId, path: PathBuf, document: RetargetMapDocument) -> Self {
        Self {
            asset_id,
            source_path: path,
            saved: document.clone(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            validation: Err("The skeleton dependencies have not been validated.".into()),
            source_skeleton: None,
            target_skeleton: None,
            preview: None,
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
    pub fn document(&self) -> &RetargetMapDocument {
        &self.document
    }
    pub fn is_dirty(&self) -> bool {
        self.saved_bytes() != self.document.source_bytes()
    }

    /// What this draft reads from the project: the skeletons of its saved map
    /// and of its edits, and the clip it previews.
    pub fn dependencies(&self) -> Vec<AssetId> {
        let mut assets = Vec::new();
        for document in [&self.saved, &self.document] {
            let descriptor = document.descriptor();
            assets.push(descriptor.source_skeleton);
            assets.push(descriptor.target_skeleton);
        }
        assets.extend(self.preview_clip());
        assets
    }

    pub fn snapshot(&self) -> RetargetEditorSnapshot {
        RetargetEditorSnapshot {
            asset_id: self.asset_id,
            source_path: self.source_path.clone(),
            source_sha256: acacia_asset::hash_bytes(self.document.source_bytes()).to_string(),
            revision: self.revision,
            descriptor: self.document.descriptor().clone(),
            dirty: self.is_dirty(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            validation: self.validation.clone(),
            source_skeleton: self.source_skeleton.clone(),
            target_skeleton: self.target_skeleton.clone(),
            preview: self
                .preview
                .as_ref()
                .map(|preview| preview.snapshot.clone()),
        }
    }

    pub fn replace_draft(&mut self, document: RetargetMapDocument) -> bool {
        if document.source_bytes() == self.document.source_bytes() {
            return false;
        }
        self.undo
            .push(std::mem::replace(&mut self.document, document));
        self.redo.clear();
        self.invalidate();
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push(std::mem::replace(&mut self.document, previous));
        self.invalidate();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.document, next));
        self.invalidate();
        true
    }

    /// Called only after source and import publication both succeeded.
    pub fn mark_applied(&mut self) {
        self.saved = self.document.clone();
        self.undo.clear();
        self.redo.clear();
    }

    pub fn set_validation(
        &mut self,
        validation: Result<(), String>,
        source: Option<SkeletonPoseView>,
        target: Option<SkeletonPoseView>,
    ) {
        self.revision = self.revision.saturating_add(1);
        self.validation = validation;
        self.source_skeleton = source;
        self.target_skeleton = target;
    }

    pub fn clear_preview(&mut self) -> bool {
        let cleared = self.preview.take().is_some();
        self.revision = self.revision.saturating_add(1);
        cleared
    }

    pub fn preview_clip(&self) -> Option<AssetId> {
        self.preview
            .as_ref()
            .map(|preview| preview.snapshot.clip_id)
    }

    pub fn set_preview(
        &mut self,
        clip_id: AssetId,
        player: Result<RetargetMotionPreview, RetargetAuthoringError>,
    ) -> Result<(), RetargetAuthoringError> {
        let time = self
            .preview
            .as_ref()
            .filter(|preview| preview.snapshot.clip_id == clip_id)
            .map_or(0.0, |preview| preview.snapshot.time);
        let preview = RetargetPreviewState::new(clip_id, time, player);
        let status = preview
            .snapshot
            .pose
            .as_ref()
            .map(|_| ())
            .map_err(|error| RetargetAuthoringError::Source(error.clone()));
        self.preview = Some(preview);
        self.revision = self.revision.saturating_add(1);
        status
    }

    pub fn scrub_preview(&mut self, time: f32) -> Result<(), RetargetAuthoringError> {
        self.preview
            .as_mut()
            .ok_or_else(|| RetargetAuthoringError::Source("Select a source clip first.".into()))?
            .scrub(time)
    }

    fn invalidate(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.validation =
            Err("The draft changed; validate it against the current skeletons.".into());
        self.source_skeleton = None;
        self.target_skeleton = None;
        if let Some(preview) = self.preview.as_mut() {
            *preview = RetargetPreviewState::new(
                preview.snapshot.clip_id,
                preview.snapshot.time,
                Err(RetargetAuthoringError::Source(
                    "The map changed; validate it to refresh the preview.".into(),
                )),
            );
        }
    }
}
