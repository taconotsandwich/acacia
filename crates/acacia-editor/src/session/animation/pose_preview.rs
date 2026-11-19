use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use std::path::PathBuf;

use crate::pose_preview::{PoseGraphPreview, PoseGraphPreviewView};
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject,
};
use crate::state::EditorPanelSnapshot;

const REFRESH: &[EditorRefreshHint] = &[EditorRefreshHint::Inspector];

/// A build replaced the graph's artifact, or left it, and the preview answers for
/// itself either way. Anything else ends it: it holds no work to lose.
impl PreviewHooks for PoseGraphPreview {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::TearDown;
        }
        if let Some((root, target)) = session.pose_preview_source() {
            self.reload(&root, &target);
        }
        PreviewDisposition::Keep
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        snapshot.pose_preview = Some(self.snapshot());
    }
}

impl EditorSession {
    pub fn pose_preview_snapshot(&self) -> Option<PoseGraphPreviewView> {
        self.preview::<PoseGraphPreview>()
            .map(|(_, preview)| preview.snapshot())
    }

    /// Run the imported artifact of graph `asset_id`, in place of any other.
    pub fn open_pose_preview(&mut self, asset_id: AssetId) -> EditorCommandResult {
        let Some((root, target)) = self.pose_preview_source() else {
            return pose_preview_failed("This project has no import service.");
        };
        if let Some((owner, preview)) = self.preview::<PoseGraphPreview>() {
            if preview.asset_id() == asset_id {
                return pose_preview_done("Pose preview is already open.");
            }
            self.close_preview(owner);
        }
        let preview = PoseGraphPreview::open(asset_id, &root, &target);
        self.open_preview(
            "pose-graph",
            PreviewSubject::Asset(asset_id),
            Box::new(preview),
        );
        pose_preview_done("Opened pose preview.")
    }

    pub fn close_pose_preview(&mut self) -> EditorCommandResult {
        match self.preview::<PoseGraphPreview>() {
            Some((owner, _)) => self.close_preview(owner),
            None => pose_preview_failed("No pose preview is open."),
        }
    }

    /// Issue a play on `state` of `channel` through the running preview.
    pub fn play_pose_state(&mut self, channel: u32, state: u16) -> EditorCommandResult {
        self.with_pose_preview(|preview| preview.play(channel, state))
    }

    /// Issue `state` to follow what `channel` was last asked to play.
    pub fn then_pose_state(&mut self, channel: u32, state: u16) -> EditorCommandResult {
        self.with_pose_preview(|preview| preview.then(channel, state))
    }

    /// Set a parameter of the running preview, as the graph's owner would at runtime.
    pub fn set_pose_parameter(&mut self, name: &str, text: &str) -> EditorCommandResult {
        let Some((_, preview)) = self.preview_mut::<PoseGraphPreview>() else {
            return pose_preview_failed("No pose preview is open.");
        };
        match preview.set_parameter(name, text) {
            Ok(()) => pose_preview_done("Set the preview's parameter."),
            Err(message) => pose_preview_failed(message),
        }
    }

    /// Evaluate the running preview `seconds` on. Without one, nothing happens.
    pub fn advance_pose_preview(&mut self, seconds: f32) {
        if let Some((_, preview)) = self.preview_mut::<PoseGraphPreview>() {
            preview.advance(seconds);
        }
    }

    fn with_pose_preview(
        &mut self,
        issue: impl FnOnce(&mut PoseGraphPreview) -> Result<(), String>,
    ) -> EditorCommandResult {
        let Some((_, preview)) = self.preview_mut::<PoseGraphPreview>() else {
            return pose_preview_failed("No pose preview is open.");
        };
        match issue(preview) {
            Ok(()) => pose_preview_done("Issued the state to the pose preview."),
            Err(message) => pose_preview_failed(message),
        }
    }

    pub(super) fn pose_preview_source(&self) -> Option<(PathBuf, ImportTarget)> {
        let service = self.project_import_service().ok()?;
        Some((PathBuf::from(self.project_path()), service.target().clone()))
    }
}

fn pose_preview_done(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(message, "animation", REFRESH.to_vec())
}

fn pose_preview_failed(message: impl Into<String>) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "animation",
        EditorCommandErrorKind::Validation,
        REFRESH.to_vec(),
    )
}
