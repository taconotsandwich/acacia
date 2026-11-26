//! Session commands over a sprite clip's frame list and clip-wide fields. Each one
//! names the selection it was made against, and a stale one is discarded.

use crate::project;
use acacia_editor::presentation::animation::animation_keys;
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};

use super::{AnimationEditing, animation_edit_rejected, commit_animation_edit};

/// Frame edits of the selected sprite clip.
pub trait SpriteFrames {
    /// Create a sprite clip with no frames, for the Animation panel to build up.
    /// Returns the command result plus the new path.
    fn create_sprite_clip(&mut self, name: &str) -> (EditorCommandResult, Option<String>);

    /// Move the selected frame `offset` places along the clip, and follow it.
    fn move_animation_frame(&mut self, stamp: &str, offset: isize) -> EditorCommandResult;

    /// Add a copy of the selected frame behind it, or a first frame, and select it.
    fn add_animation_frame(&mut self, stamp: &str) -> EditorCommandResult;

    /// Remove the selected frame and select what took its place.
    fn remove_animation_frame(&mut self, stamp: &str) -> EditorCommandResult;

    fn set_animation_frame_sprite(&mut self, stamp: &str, sprite: &str) -> EditorCommandResult;

    fn edit_animation_repeat_count(&mut self, stamp: &str, value: &str) -> EditorCommandResult;

    fn set_animation_direction(&mut self, stamp: &str, direction: &str) -> EditorCommandResult;
}

impl SpriteFrames for EditorSession {
    fn create_sprite_clip(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let outcome = self
            .edit_context()
            .project(|service, state| project::create_sprite_clip_asset(service, state, name));
        match outcome {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created sprite clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.edit_context()
                    .report("Create sprite clip failed", "assets", err),
                None,
            ),
        }
    }

    fn move_animation_frame(&mut self, stamp: &str, offset: isize) -> EditorCommandResult {
        let Some((asset_id, index)) = selected_sprite_frame(self, stamp) else {
            return animation_edit_rejected();
        };
        // Moving past the start names no frame, which the edit refuses.
        let target = index.checked_add_signed(offset).unwrap_or(usize::MAX);
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_move_frame(service, state, &asset_id, index, target)
        });
        let result = commit_animation_edit(self, outcome, "Move animation frame failed");
        if result.is_success() {
            self.select_animation_key(target);
        }
        result
    }

    fn add_animation_frame(&mut self, stamp: &str) -> EditorCommandResult {
        let Some((asset_id, after)) = selected_sprite_clip(self, stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_add_frame(service, state, &asset_id, after)
        });
        let result = commit_animation_edit(self, outcome, "Add animation frame failed");
        if result.is_success() {
            self.select_animation_key(after.map_or(0, |after| after + 1));
        }
        result
    }

    fn remove_animation_frame(&mut self, stamp: &str) -> EditorCommandResult {
        let Some((asset_id, index)) = selected_sprite_frame(self, stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_remove_frame(service, state, &asset_id, index)
        });
        let result = commit_animation_edit(self, outcome, "Remove animation frame failed");
        if result.is_success() {
            let remaining = self
                .snapshot()
                .animation_panel
                .map_or(0, |view| animation_keys(&view).count());
            self.select_animation_key(index.min(remaining.saturating_sub(1)));
        }
        result
    }

    fn set_animation_frame_sprite(&mut self, stamp: &str, sprite: &str) -> EditorCommandResult {
        let Some((asset_id, index)) = selected_sprite_frame(self, stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_set_frame_sprite(
                service, state, &asset_id, index, sprite,
            )
        });
        commit_animation_edit(self, outcome, "Set animation frame sprite failed")
    }

    fn edit_animation_repeat_count(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some((asset_id, _)) = selected_sprite_clip(self, stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_set_repeat_count(service, state, &asset_id, value)
        });
        commit_animation_edit(self, outcome, "Set animation repeat count failed")
    }

    fn set_animation_direction(&mut self, stamp: &str, direction: &str) -> EditorCommandResult {
        let Some((asset_id, _)) = selected_sprite_clip(self, stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.edit_context().project(|service, state| {
            project::sprite_animation_clip_set_direction(service, state, &asset_id, direction)
        });
        commit_animation_edit(self, outcome, "Set animation direction failed")
    }
}

/// The clip and frame an edit applies to, while its stamp still names them.
fn selected_sprite_frame(session: &EditorSession, stamp: &str) -> Option<(String, usize)> {
    let snapshot = session.snapshot();
    let selection = snapshot.animation_selection;
    if !selection.key_duration_editable || selection.duration_stamp != stamp {
        return None;
    }
    Some((
        snapshot.animation_panel?.asset_id,
        selection.selected?.index,
    ))
}

/// The clip a clip-wide edit applies to, and its selected frame if any.
fn selected_sprite_clip(session: &EditorSession, stamp: &str) -> Option<(String, Option<usize>)> {
    let snapshot = session.snapshot();
    let selection = snapshot.animation_selection;
    if !selection.clip_editable || selection.clip_stamp != stamp {
        return None;
    }
    let frame = selection.selected.map(|key| key.index);
    Some((snapshot.animation_panel?.asset_id, frame))
}
