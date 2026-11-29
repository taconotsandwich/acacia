//! Timeline authoring on the editor session: asset edits, track-panel
//! gestures, key edits and the scrub preview.

mod interaction;
mod keys;
mod preview;
pub(crate) mod registration;

use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::{EditorStateError, TimelineSampleEdit};
use acacia_node::NodeFile;

use crate::project;

pub use interaction::TimelineGestures;
pub use keys::TimelineKeys;
pub use preview::TimelineScrub;

/// Edits to a timeline asset, journaled with the session's history.
pub trait TimelineEditing {
    /// Create an empty timeline asset (the timeline editor's "New Timeline").
    /// Returns the command result plus the new path.
    fn create_timeline(
        &mut self,
        name: &str,
        duration: f32,
    ) -> (EditorCommandResult, Option<String>);

    /// Sample the selected timeline at scrub time `time` (seconds) into the
    /// edits its tracks produce at that instant. Read-only: it drives the
    /// edit-time scrub preview without mutating authoring state or the asset file
    /// (M4). Returns an empty vector when the selection is not a timeline.
    fn sample_selected_timeline(&self, time: f32) -> Vec<TimelineSampleEdit>;

    /// Build the scrubbed scene the viewport previews at time `time`: the current
    /// authoring scene with the selected timeline's sampled transforms folded in.
    /// Read-only (it serializes a fresh [`acacia_node::NodeFile`] and overlays the
    /// sample) so the editor's authoritative scene is never touched; releasing the
    /// scrub re-reflects the untouched authoring scene. When the selection is not a
    /// timeline (or the timeline drives nothing at `time`) this is just the
    /// authoring scene, so the preview is a no-op. (M4)
    fn preview_timeline_scene(&self, time: f32) -> Result<NodeFile, EditorStateError>;

    /// Append a new track lane to the timeline asset.
    fn timeline_add_track(
        &mut self,
        asset_id: &str,
        name: &str,
        type_name: &str,
    ) -> EditorCommandResult;

    /// Remove a track lane (and its clips) from the timeline asset.
    fn timeline_remove_track(&mut self, asset_id: &str, track_id: &str) -> EditorCommandResult;

    /// Append a clip to a track lane.
    fn timeline_add_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        start: f64,
        duration: f64,
    ) -> EditorCommandResult;

    /// Remove a clip from a track lane.
    fn timeline_remove_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
    ) -> EditorCommandResult;

    /// Move a clip along its lane (drag the clip body): set a new start.
    fn timeline_move_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
    ) -> EditorCommandResult;

    /// Trim a clip (drag an edge): set a new start and duration.
    fn timeline_trim_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
        new_duration: f64,
    ) -> EditorCommandResult;

    /// Change one field of a clip's payload through its track's descriptor.
    fn timeline_edit_clip_payload(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult;

    /// Add a marker of type `type_name` to the timeline.
    fn timeline_add_marker(
        &mut self,
        asset_id: &str,
        type_name: &str,
        time: f64,
    ) -> EditorCommandResult;

    /// Remove a marker from the timeline.
    fn timeline_remove_marker(&mut self, asset_id: &str, marker_id: &str) -> EditorCommandResult;
}

impl TimelineEditing for EditorSession {
    fn create_timeline(
        &mut self,
        name: &str,
        duration: f32,
    ) -> (EditorCommandResult, Option<String>) {
        let mut cx = self.edit_context();
        match cx.project(|service, state| {
            project::create_timeline_asset(service, state, name, duration)
        }) {
            Ok(path) => (
                EditorCommandResult::succeeded(
                    format!("Created timeline {path}."),
                    "assets",
                    vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
                ),
                Some(path),
            ),
            Err(err) => (cx.report("Create timeline failed", "assets", err), None),
        }
    }

    fn sample_selected_timeline(&self, time: f32) -> Vec<TimelineSampleEdit> {
        project::sample_selected_timeline(self.editor_state(), time)
    }

    fn preview_timeline_scene(&self, time: f32) -> Result<NodeFile, EditorStateError> {
        let mut scene = self.to_node_file()?;
        let edits = project::sample_selected_timeline(self.editor_state(), time);
        project::apply_timeline_sample(&mut scene, &edits);
        Ok(scene)
    }

    fn timeline_add_track(
        &mut self,
        asset_id: &str,
        name: &str,
        type_name: &str,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_add_track(service, state, asset_id, name, type_name).map(|(op, _)| op)
        });
        cx.commit(outcome, "timeline", "Add timeline track failed")
    }

    fn timeline_remove_track(&mut self, asset_id: &str, track_id: &str) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_remove_track(service, state, asset_id, track_id)
        });
        cx.commit(outcome, "timeline", "Remove timeline track failed")
    }

    fn timeline_add_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        start: f64,
        duration: f64,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_add_clip(service, state, asset_id, track_id, start, duration)
                .map(|(op, _)| op)
        });
        cx.commit(outcome, "timeline", "Add timeline clip failed")
    }

    fn timeline_remove_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_remove_clip(service, state, asset_id, track_id, clip_id)
        });
        cx.commit(outcome, "timeline", "Remove timeline clip failed")
    }

    fn timeline_move_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_move_clip(service, state, asset_id, track_id, clip_id, new_start)
        });
        cx.commit(outcome, "timeline", "Move timeline clip failed")
    }

    fn timeline_trim_clip(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        new_start: f64,
        new_duration: f64,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_trim_clip(
                service,
                state,
                asset_id,
                track_id,
                clip_id,
                new_start,
                new_duration,
            )
        });
        cx.commit(outcome, "timeline", "Trim timeline clip failed")
    }

    fn timeline_edit_clip_payload(
        &mut self,
        asset_id: &str,
        track_id: &str,
        clip_id: &str,
        field: &str,
        value: &str,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_edit_clip_payload(
                service, state, asset_id, track_id, clip_id, field, value,
            )
        });
        cx.commit(outcome, "timeline", "Edit timeline clip failed")
    }

    fn timeline_add_marker(
        &mut self,
        asset_id: &str,
        type_name: &str,
        time: f64,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_add_marker(service, state, asset_id, type_name, time)
                .map(|(op, _)| op)
        });
        cx.commit(outcome, "timeline", "Add timeline marker failed")
    }

    fn timeline_remove_marker(&mut self, asset_id: &str, marker_id: &str) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| {
            project::timeline_remove_marker(service, state, asset_id, marker_id)
        });
        cx.commit(outcome, "timeline", "Remove timeline marker failed")
    }
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
