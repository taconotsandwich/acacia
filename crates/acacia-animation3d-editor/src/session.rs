//! The animation editor's session commands: the Animation panel's clip
//! keys and timing, clip, pose and animator previews, IK, pose masks,
//! montages, motion databases, retarget maps and sprite frames, each a
//! trait implemented on the editor session.

use acacia_editor::presentation::animation::AnimationSelection;
use acacia_editor::project::{AssetFilesystemOperation, EditorProjectError};
use acacia_editor::session::edit_context::{ASSET_EDIT_REFRESH_HINTS, ASSET_META_REFRESH_HINTS};
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};

use crate::project;

mod clip_preview;
mod draft;
#[cfg(feature = "graph")]
mod ik;
#[cfg(any(feature = "graph", feature = "animation2d"))]
mod inspection;
mod keys;
mod montage;
mod motion_database;
#[cfg(feature = "graph")]
mod pose_layers;
mod pose_preview;
#[cfg(any(feature = "graph", feature = "animation2d"))]
mod preview;
pub(crate) mod registration;
mod retarget;
mod sprite_frames;
#[cfg(feature = "animation2d")]
mod sprite_inspection;
#[cfg(feature = "animation2d")]
mod sprite_preview;

use clip_preview::seek_clip_preview;
#[cfg(feature = "animation2d")]
use sprite_preview::hold_animation_preview_at;

pub use clip_preview::ClipPreviewing;
#[cfg(feature = "graph")]
pub use ik::IKEditing;
#[cfg(any(feature = "graph", feature = "animation2d"))]
pub use inspection::{
    AnimationInspecting, AnimationInspection, AnimationInspectionError, AnimationInspectionSource, InspectedAnimator,
    InspectedSprite,
};
pub use keys::AnimationKeys;
pub use montage::MontageEditing;
pub use motion_database::MotionDatabaseEditing;
#[cfg(feature = "graph")]
pub use pose_layers::PoseMaskEditing;
pub use pose_preview::PosePreviewing;
#[cfg(any(feature = "graph", feature = "animation2d"))]
pub use preview::AnimatorPreviewing;
pub use retarget::RetargetEditing;
pub use sprite_frames::SpriteFrames;
#[cfg(feature = "animation2d")]
pub use sprite_preview::SpritePreviewing;

/// The Animation panel's clip commands: the key selection and scrub, and
/// the clip's sample rate and key durations.
pub trait AnimationEditing {
    fn select_animation_key(&mut self, index: usize) -> AnimationSelection;

    fn scrub_animation(&mut self, time: f32) -> AnimationSelection;

    fn edit_animation_sample_rate(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    fn edit_animation_key_duration(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    /// Create an empty animation-clip asset for inspection in the Animation window.
    /// Returns the command result plus the new path.
    fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>);

    fn sprite_animation_clip_set_sample_rate(&mut self, asset_id: &str, sample_rate: &str) -> EditorCommandResult;

    fn animation_clip_3d_set_sample_rate(&mut self, asset_id: &str, sample_rate: &str) -> EditorCommandResult;

    fn sprite_animation_clip_set_key_duration(
        &mut self,
        asset_id: &str,
        key_index: usize,
        duration: &str,
    ) -> EditorCommandResult;
}

impl AnimationEditing for EditorSession {
    fn select_animation_key(&mut self, index: usize) -> AnimationSelection {
        let selection = self.animation_view().select(&self.snapshot(), index);
        seek_clip_preview(self, selection.playhead);
        #[cfg(feature = "animation2d")]
        hold_animation_preview_at(self, selection.playhead);
        self.publish_snapshot();
        selection
    }

    fn scrub_animation(&mut self, time: f32) -> AnimationSelection {
        let selection = self.animation_view().scrub(&self.snapshot(), time);
        seek_clip_preview(self, selection.playhead);
        #[cfg(feature = "animation2d")]
        hold_animation_preview_at(self, selection.playhead);
        self.publish_snapshot();
        selection
    }

    fn edit_animation_sample_rate(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.animation_selection.sample_rate_editable || snapshot.animation_selection.sample_rate_stamp != stamp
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
            "acacia.animation3d.animationclip3d" => self.animation_clip_3d_set_sample_rate(&view.asset_id, value),
            _ => animation_edit_rejected(),
        }
    }

    fn edit_animation_key_duration(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        if !snapshot.animation_selection.key_duration_editable || snapshot.animation_selection.duration_stamp != stamp {
            return animation_edit_rejected();
        }
        let (Some(view), Some(key)) = (snapshot.animation_panel, snapshot.animation_selection.selected) else {
            return animation_edit_rejected();
        };
        self.sprite_animation_clip_set_key_duration(&view.asset_id, key.index, value)
    }

    fn create_animation_clip(
        &mut self,
        name: &str,
        duration: f32,
        sample_rate: f32,
    ) -> (EditorCommandResult, Option<String>) {
        let outcome = self.edit_context().project(|service, state| {
            project::create_animation_clip_asset(service, state, name, duration, sample_rate)
        });
        commit_clip_creation(self, outcome, "animation clip")
    }

    fn sprite_animation_clip_set_sample_rate(&mut self, asset_id: &str, sample_rate: &str) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_set_sample_rate(service, state, asset_id, sample_rate)
        });
        commit_animation_edit(self, outcome, "Set animation sample rate failed")
    }

    fn animation_clip_3d_set_sample_rate(&mut self, asset_id: &str, sample_rate: &str) -> EditorCommandResult {
        let outcome = self
            .edit_context()
            .project(|service, state| project::animation_clip3d_set_sample_rate(service, state, asset_id, sample_rate));
        commit_animation_edit(self, outcome, "Set animation sample rate failed")
    }

    fn sprite_animation_clip_set_key_duration(
        &mut self,
        asset_id: &str,
        key_index: usize,
        duration: &str,
    ) -> EditorCommandResult {
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_set_key_duration(service, state, asset_id, key_index, duration)
        });
        commit_animation_edit(self, outcome, "Set animation key duration failed")
    }
}

/// Journal the creation of a `kind` clip as one undo step and answer its path.
fn commit_clip_creation(
    session: &mut EditorSession,
    outcome: Result<(AssetFilesystemOperation, String), EditorProjectError>,
    kind: &str,
) -> (EditorCommandResult, Option<String>) {
    session.edit_context().commit_with(
        outcome,
        "assets",
        &ASSET_META_REFRESH_HINTS,
        |_, path| (format!("Created {kind} {path}."), format!("{path} is already there.")),
        |_, _| {},
        |session, err| {
            session
                .edit_context()
                .report(&format!("Create {kind} failed"), "assets", err)
        },
    )
}

/// Journal an animation clip timing edit and repaint every surface that can
/// show the clip or a bound instance using it.
fn commit_animation_edit(
    session: &mut EditorSession,
    outcome: Result<AssetFilesystemOperation, EditorProjectError>,
    error_prefix: &str,
) -> EditorCommandResult {
    session
        .edit_context()
        .commit_with(
            outcome.map(|operation| (operation, ())),
            "animation",
            &ASSET_EDIT_REFRESH_HINTS,
            |operation, ()| {
                (
                    format!("{}.", operation.label),
                    format!("{} had no effect.", operation.label),
                )
            },
            |_, ()| {},
            |session, err| session.edit_context().report(error_prefix, "animation", err),
        )
        .0
}

fn animation_edit_rejected() -> EditorCommandResult {
    EditorCommandResult::failed(
        "Animation selection changed or is read-only; the edit was discarded.",
        "animation",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
