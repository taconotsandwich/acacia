use super::{EditorCommandResult, EditorProjectError, EditorRefreshHint, EditorSession, project};

#[path = "animation/clip_preview.rs"]
mod clip_preview;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "animation/ik.rs"]
mod ik;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "animation/inspection.rs"]
mod inspection;
#[path = "animation/keys.rs"]
mod keys;
#[path = "animation/montage.rs"]
mod montage;
#[path = "animation/motion_database.rs"]
mod motion_database;
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
#[path = "animation/pose_layers.rs"]
mod pose_layers;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "animation/pose_preview.rs"]
mod pose_preview;
#[cfg(feature = "editor-package-acacia-graph")]
#[path = "animation/preview.rs"]
mod preview;
#[path = "animation/retarget.rs"]
mod retarget;
#[path = "animation/sprite_frames.rs"]
mod sprite_frames;
#[cfg(all(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-graph"
))]
#[path = "animation/sprite_inspection.rs"]
mod sprite_inspection;
#[cfg(feature = "editor-package-acacia-animation2d")]
#[path = "animation/sprite_preview.rs"]
mod sprite_preview;

#[cfg(feature = "editor-package-acacia-graph")]
pub use inspection::{
    AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedAnimator,
    InspectedSprite,
};

impl EditorSession {
    pub fn select_animation_key(
        &mut self,
        index: usize,
    ) -> crate::presentation::animation::AnimationSelection {
        let selection = self.animation_view.select(&self.snapshot(), index);
        self.seek_clip_preview(selection.playhead);
        #[cfg(feature = "editor-package-acacia-animation2d")]
        self.hold_animation_preview_at(selection.playhead);
        self.publish_snapshot();
        selection
    }

    pub fn scrub_animation(
        &mut self,
        time: f32,
    ) -> crate::presentation::animation::AnimationSelection {
        let selection = self.animation_view.scrub(&self.snapshot(), time);
        self.seek_clip_preview(selection.playhead);
        #[cfg(feature = "editor-package-acacia-animation2d")]
        self.hold_animation_preview_at(selection.playhead);
        self.publish_snapshot();
        selection
    }

    pub fn edit_animation_sample_rate(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.animation_selection.sample_rate_editable
            || snapshot.animation_selection.sample_rate_stamp != stamp
        {
            return animation_edit_rejected();
        }
        let Some(view) = snapshot.animation_panel else {
            return animation_edit_rejected();
        };
        match view.clip_kind.as_str() {
            "acacia.animation2d.spriteanimationclip" => {
                self.sprite_animation_clip_set_sample_rate(&view.asset_id, value)
            }
            "acacia.animation3d.animationclip3d" => {
                self.animation_clip3d_set_sample_rate(&view.asset_id, value)
            }
            _ => animation_edit_rejected(),
        }
    }

    pub fn edit_animation_key_duration(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.animation_selection.key_duration_editable
            || snapshot.animation_selection.duration_stamp != stamp
        {
            return animation_edit_rejected();
        }
        let (Some(view), Some(key)) = (
            snapshot.animation_panel,
            snapshot.animation_selection.selected,
        ) else {
            return animation_edit_rejected();
        };
        self.sprite_animation_clip_set_key_duration(&view.asset_id, key.index, value)
    }

    /// Create an empty animation-clip asset for inspection in the Animation window.
    /// Returns the command result plus the new path.
    pub fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Create animation clip failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_animation_clip_asset(
            &service,
            &mut self.workspace.state,
            name,
            duration,
            sample_rate,
        ) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created animation clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create animation clip failed", "assets", err),
                None,
            ),
        }
    }

    /// Journal an animation clip timing edit and repaint every surface that can
    /// show the clip or a bound instance using it.
    fn commit_animation_edit(
        &mut self,
        outcome: Result<project::AssetFilesystemOperation, EditorProjectError>,
        error_prefix: &str,
    ) -> EditorCommandResult {
        match outcome {
            Ok(operation) => {
                let label = operation.label.clone();
                let refresh_hints = vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Assets,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ];
                if operation.has_effect() {
                    self.record_asset_operation(operation);
                    EditorCommandResult::succeeded(format!("{label}."), "animation", refresh_hints)
                } else {
                    EditorCommandResult::no_op(
                        format!("{label} had no effect."),
                        "animation",
                        refresh_hints,
                    )
                }
            }
            Err(err) => self.report_project_error(error_prefix, "animation", err),
        }
    }

    pub fn sprite_animation_clip_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_set_sample_rate(
                &service,
                &mut self.workspace.state,
                asset_id,
                sample_rate,
            )
        });
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn animation_clip3d_set_sample_rate(
        &mut self,
        asset_id: &str,
        sample_rate: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::animation_clip3d_set_sample_rate(
                &service,
                &mut self.workspace.state,
                asset_id,
                sample_rate,
            )
        });
        self.commit_animation_edit(outcome, "Set animation sample rate failed")
    }

    pub fn sprite_animation_clip_set_key_duration(
        &mut self,
        asset_id: &str,
        key_index: usize,
        duration: &str,
    ) -> EditorCommandResult {
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_set_key_duration(
                &service,
                &mut self.workspace.state,
                asset_id,
                key_index,
                duration,
            )
        });
        self.commit_animation_edit(outcome, "Set animation key duration failed")
    }
}

fn animation_edit_rejected() -> EditorCommandResult {
    EditorCommandResult::failed(
        "Animation selection changed or is read-only; the edit was discarded.",
        "animation",
        super::EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}
