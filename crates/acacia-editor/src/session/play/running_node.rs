//! Edits to a node only the running game holds: one the game created, which
//! the authored world lacks. The Inspector edits it with the setters it edits
//! an authored node with, on a state that holds that node alone, and sends
//! the game each part of the node the edit changed; a script field edit runs
//! the script's component editor as on an authored node. Nothing is
//! recorded, and the authored world does not change.

use std::sync::Arc;

use acacia_node::NodeData;

use super::live_edits::live_edits;
use crate::play::LiveNodeEdit;
use crate::session::component_editors::refused_by_component_editor;
use crate::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{EditorState, EditorStateError, Node};

impl EditorSession {
    /// The running world's nodes, while the editor holds them.
    pub(in crate::session) fn play_world_nodes(&self) -> Option<Arc<Vec<Arc<Node>>>> {
        self.play.focused().live_nodes()
    }

    /// Whether an edit to `id` must resolve through the running world. The
    /// backend checks existence even before a panel has fetched its nodes.
    pub(crate) fn is_running_only_node(&self, id: &str) -> bool {
        self.play_session_state().is_active() && !self.workspace.state.expanded_nodes().iter().any(|node| node.id == id)
    }

    /// Edit `id`, a node only the running game holds, with `write`, and send
    /// the game `named`, the part of the node the edit names, then each
    /// other part it changed.
    pub(crate) fn edit_running_node(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        write: impl FnOnce(&mut EditorState) -> Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        let edited = self.running_node_state(id).and_then(|(mut state, before)| {
            write(&mut state).map_err(|error| error.to_string())?;
            self.send_running_node_edit(id, named, &before, &state)
        });
        self.running_node_edited(edited)
    }

    /// Edit a component or script on `id`, a node only the running game holds,
    /// with `write` as [`Self::edit_running_node`] does, through the component
    /// editors as an authored edit goes: `OnAdded` runs on attach, `Validate`
    /// may refuse a field edit and `OnChanged` follows it up, and the game
    /// gets the parts of the node that changed.
    pub(crate) fn edit_running_node_with_editors(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        changed: Option<&str>,
        write: impl FnOnce(&mut EditorState) -> Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        let (mut state, before) = match self.running_node_state(id) {
            Ok(running) => running,
            Err(error) => return self.running_node_edited(Err(error)),
        };
        let edited = match self.write_through_component_editors(&mut state, changed, write) {
            Ok(Some(refusal)) => return refused_by_component_editor(refusal),
            Ok(None) => self.send_running_node_edit(id, named, &before, &state),
            Err(error) => Err(error.to_string()),
        };
        self.running_node_edited(edited)
    }

    fn running_node_edited(&mut self, edited: Result<(), String>) -> EditorCommandResult {
        match edited {
            Ok(()) => {
                EditorCommandResult::succeeded("Edited the running node.", "play", vec![EditorRefreshHint::Inspector])
            }
            Err(error) => {
                let message = format!("Running node edit blocked: {error}");
                self.workspace.state.report_error(&message, "play");
                EditorCommandResult::failed(
                    message,
                    "play",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
                )
            }
        }
    }

    /// A state that holds `id`, a node only the running game holds, alone,
    /// and the node as the game holds it.
    fn running_node_state(&mut self, id: &str) -> Result<(EditorState, NodeData), String> {
        if !self.play.focused().has_active_backend() {
            return Err("no play session is active".to_string());
        }
        let node = self.play.focused_mut().node_for_edit(id)?;
        let state = self.workspace.state.for_running_node(node);
        let before = state.node_data_for_live_edit(id).map_err(|error| error.to_string())?;
        Ok((state, before))
    }

    /// Send the game `named`, then each other part of `id` that `state`
    /// changed from `before`.
    fn send_running_node_edit(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        before: &NodeData,
        state: &EditorState,
    ) -> Result<(), String> {
        let after = state.node_data_for_live_edit(id).map_err(|error| error.to_string())?;
        for edit in live_edits(named, before, &after) {
            self.play
                .focused_mut()
                .apply_node(&after, &edit)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
