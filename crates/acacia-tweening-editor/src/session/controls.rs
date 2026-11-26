use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use acacia_editor::state::TimelinePanelView;

use super::TweenEditing;

/// The Timeline panel's tween gestures, on the published tween view.
pub trait TweenControls {
    /// Add a clip of `kind` under the selected track of the tween at
    /// `revision`.
    fn compose_selected_tween(
        &mut self,
        revision: &str,
        kind: &str,
        placement: &str,
        at: f64,
    ) -> EditorCommandResult;

    /// Move the clip `clip` of `view` under the track `track`, at `at`.
    fn move_tween_view_clip(
        &mut self,
        view: &TimelinePanelView,
        track: &str,
        clip: &str,
        at: f64,
    ) -> EditorCommandResult;

    /// Remove the clip `clip` of `view`.
    fn remove_tween_view_clip(
        &mut self,
        view: &TimelinePanelView,
        clip: &str,
    ) -> EditorCommandResult;
}

impl TweenControls for EditorSession {
    fn compose_selected_tween(
        &mut self,
        revision: &str,
        kind: &str,
        placement: &str,
        at: f64,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let Some(view) = snapshot
            .timeline_panel
            .filter(|view| view.is_tween && view.revision == revision)
        else {
            return stale();
        };
        let parent = &snapshot.timeline_selection.track;
        if !view.tracks.iter().any(|track| track.id == *parent) {
            return stale();
        }
        let Some(parent) = node_index(parent) else {
            return stale();
        };
        self.tween_compose(&view.asset_id, parent, kind, placement, at)
    }

    fn move_tween_view_clip(
        &mut self,
        view: &TimelinePanelView,
        track: &str,
        clip: &str,
        at: f64,
    ) -> EditorCommandResult {
        if !view
            .clips
            .iter()
            .any(|row| row.id == clip && row.track_id == track)
        {
            return stale();
        }
        let (Some(parent), Some(node)) = (node_index(track), node_index(clip)) else {
            return stale();
        };
        self.tween_move_clip(&view.asset_id, node, parent, at)
    }

    fn remove_tween_view_clip(
        &mut self,
        view: &TimelinePanelView,
        clip: &str,
    ) -> EditorCommandResult {
        if !view.clips.iter().any(|row| row.id == clip) {
            return stale();
        }
        let Some(node) = node_index(clip) else {
            return stale();
        };
        self.tween_remove_clip(&view.asset_id, node)
    }
}

fn node_index(label: &str) -> Option<usize> {
    label.rsplit_once('#')?.1.parse().ok()
}
fn stale() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The tween changed. Use the refreshed controls.",
        "tween",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Assets, EditorRefreshHint::Inspector],
    )
}
