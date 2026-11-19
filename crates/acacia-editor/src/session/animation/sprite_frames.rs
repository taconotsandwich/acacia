//! Session commands over a sprite clip's frame list and clip-wide fields. Each one
//! names the selection it was made against, and a stale one is discarded.

use crate::presentation::animation::animation_keys;
use crate::session::project;
use crate::session::{EditorCommandResult, EditorRefreshHint, EditorSession};

use super::animation_edit_rejected;

impl EditorSession {
    /// Create a sprite clip with no frames, for the Animation panel to build up.
    /// Returns the command result plus the new path.
    pub fn create_sprite_clip(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Create sprite clip failed", "assets", error),
                    None,
                );
            }
        };
        match project::create_sprite_clip_asset(&service, &mut self.workspace.state, name) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created sprite clip {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (
                self.report_project_error("Create sprite clip failed", "assets", err),
                None,
            ),
        }
    }

    /// The clip and frame an edit applies to, while its stamp still names them.
    fn selected_sprite_frame(&self, stamp: &str) -> Option<(String, usize)> {
        let snapshot = self.snapshot();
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
    fn selected_sprite_clip(&self, stamp: &str) -> Option<(String, Option<usize>)> {
        let snapshot = self.snapshot();
        let selection = snapshot.animation_selection;
        if !selection.clip_editable || selection.clip_stamp != stamp {
            return None;
        }
        let frame = selection.selected.map(|key| key.index);
        Some((snapshot.animation_panel?.asset_id, frame))
    }

    /// Move the selected frame `offset` places along the clip, and follow it.
    pub fn move_animation_frame(&mut self, stamp: &str, offset: isize) -> EditorCommandResult {
        let Some((asset_id, index)) = self.selected_sprite_frame(stamp) else {
            return animation_edit_rejected();
        };
        // Moving past the start names no frame, which the edit refuses.
        let target = index.checked_add_signed(offset).unwrap_or(usize::MAX);
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_move_frame(
                &service,
                &mut self.workspace.state,
                &asset_id,
                index,
                target,
            )
        });
        let result = self.commit_animation_edit(outcome, "Move animation frame failed");
        if result.is_success() {
            self.select_animation_key(target);
        }
        result
    }

    /// Add a copy of the selected frame behind it, or a first frame, and select it.
    pub fn add_animation_frame(&mut self, stamp: &str) -> EditorCommandResult {
        let Some((asset_id, after)) = self.selected_sprite_clip(stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_add_frame(
                &service,
                &mut self.workspace.state,
                &asset_id,
                after,
            )
        });
        let result = self.commit_animation_edit(outcome, "Add animation frame failed");
        if result.is_success() {
            self.select_animation_key(after.map_or(0, |after| after + 1));
        }
        result
    }

    /// Remove the selected frame and select what took its place.
    pub fn remove_animation_frame(&mut self, stamp: &str) -> EditorCommandResult {
        let Some((asset_id, index)) = self.selected_sprite_frame(stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_remove_frame(
                &service,
                &mut self.workspace.state,
                &asset_id,
                index,
            )
        });
        let result = self.commit_animation_edit(outcome, "Remove animation frame failed");
        if result.is_success() {
            let remaining = self
                .snapshot()
                .animation_panel
                .map_or(0, |view| animation_keys(&view).count());
            self.select_animation_key(index.min(remaining.saturating_sub(1)));
        }
        result
    }

    pub fn set_animation_frame_sprite(&mut self, stamp: &str, sprite: &str) -> EditorCommandResult {
        let Some((asset_id, index)) = self.selected_sprite_frame(stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_set_frame_sprite(
                &service,
                &mut self.workspace.state,
                &asset_id,
                index,
                sprite,
            )
        });
        self.commit_animation_edit(outcome, "Set animation frame sprite failed")
    }

    pub fn edit_animation_repeat_count(&mut self, stamp: &str, value: &str) -> EditorCommandResult {
        let Some((asset_id, _)) = self.selected_sprite_clip(stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_set_repeat_count(
                &service,
                &mut self.workspace.state,
                &asset_id,
                value,
            )
        });
        self.commit_animation_edit(outcome, "Set animation repeat count failed")
    }

    pub fn set_animation_direction(&mut self, stamp: &str, direction: &str) -> EditorCommandResult {
        let Some((asset_id, _)) = self.selected_sprite_clip(stamp) else {
            return animation_edit_rejected();
        };
        let outcome = self.project_import_service().and_then(|service| {
            project::sprite_animation_clip_set_direction(
                &service,
                &mut self.workspace.state,
                &asset_id,
                direction,
            )
        });
        self.commit_animation_edit(outcome, "Set animation direction failed")
    }
}
