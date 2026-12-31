//! Tween authoring on the editor session: asset edits, the Timeline
//! panel's tween controls and the scene preview's bindings.

mod controls;
mod preview;
pub(crate) mod registration;

use acacia_editor::session::edit_context::ASSET_META_REFRESH_HINTS;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_tween::TweenClip;

use crate::project;

pub use controls::TweenControls;
pub use preview::{TweenPreviewRequestError, TweenPreviewing};

/// Edits to a tween asset, journaled with the session's history.
pub trait TweenEditing {
    /// Add a clip of `kind` under node `parent`, placed by `placement`.
    fn tween_compose(
        &mut self,
        asset_id: &str,
        parent: usize,
        kind: &str,
        placement: &str,
        at: f64,
    ) -> EditorCommandResult;

    /// Create an empty tween asset; returns the result and the new path.
    fn create_tween(&mut self, name: &str) -> (EditorCommandResult, Option<String>);

    /// Insert `clip` under node `parent` at `at` seconds.
    fn tween_insert_clip(&mut self, asset_id: &str, parent: usize, at: f64, clip: &TweenClip) -> EditorCommandResult;

    /// Remove node `node` and its children.
    fn tween_remove_clip(&mut self, asset_id: &str, node: usize) -> EditorCommandResult;

    /// Move node `node` under node `parent`, at `at` seconds.
    fn tween_move_clip(&mut self, asset_id: &str, node: usize, parent: usize, at: f64) -> EditorCommandResult;

    /// Set the field at path `field` of node `node`.
    fn tween_set_field(
        &mut self,
        asset_id: &str,
        node: usize,
        field: &str,
        value: serde_json::Value,
    ) -> EditorCommandResult;
}

impl TweenEditing for EditorSession {
    fn tween_compose(
        &mut self,
        asset_id: &str,
        parent: usize,
        kind: &str,
        placement: &str,
        at: f64,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome =
            cx.project(|service, state| project::tween_compose(service, state, asset_id, parent, kind, placement, at));
        cx.commit(outcome, "tween", "Tween edit failed")
    }

    fn create_tween(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let mut cx = self.edit_context();
        let created = cx.project(|service, state| project::create_tween_asset(service, state, name));
        cx.commit_with(
            created,
            "assets",
            &ASSET_META_REFRESH_HINTS,
            |_, path| (format!("Created tween {path}."), format!("{path} is already there.")),
            |_, _| {},
            |session, error| session.edit_context().report("Create tween failed", "assets", error),
        )
    }

    fn tween_insert_clip(&mut self, asset_id: &str, parent: usize, at: f64, clip: &TweenClip) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome =
            cx.project(|service, state| project::tween_insert_clip(service, state, asset_id, parent, at, clip));
        cx.commit(outcome, "tween", "Tween edit failed")
    }

    fn tween_remove_clip(&mut self, asset_id: &str, node: usize) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| project::tween_remove_clip(service, state, asset_id, node));
        cx.commit(outcome, "tween", "Tween edit failed")
    }

    fn tween_move_clip(&mut self, asset_id: &str, node: usize, parent: usize, at: f64) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome = cx.project(|service, state| project::tween_move_clip(service, state, asset_id, node, parent, at));
        cx.commit(outcome, "tween", "Tween edit failed")
    }

    fn tween_set_field(
        &mut self,
        asset_id: &str,
        node: usize,
        field: &str,
        value: serde_json::Value,
    ) -> EditorCommandResult {
        let mut cx = self.edit_context();
        let outcome =
            cx.project(|service, state| project::tween_set_field(service, state, asset_id, node, field, value));
        cx.commit(outcome, "tween", "Tween edit failed")
    }
}
