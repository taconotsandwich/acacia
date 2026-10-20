//! Edits to a node only the running game holds: one the game created, which
//! the authored world lacks. The Inspector edits it with the setters it edits
//! an authored node with, on a state that holds that node alone, and sends
//! the game each part of the node the edit changed. Nothing is recorded, and
//! the authored world does not change.

use std::sync::Arc;

use super::live_edits::live_edits;
use crate::play::LiveNodeEdit;
use crate::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
};
use crate::state::{EditorState, EditorStateError, Node};

impl EditorSession {
    /// The running world's nodes, while the editor holds them.
    pub(in crate::session) fn play_world_nodes(&self) -> Option<Arc<Vec<Node>>> {
        self.play.live_nodes()
    }

    /// Whether `id` names a node of the running world that the authored one
    /// lacks.
    pub(in crate::session) fn is_running_only_node(&self, id: &str) -> bool {
        self.play
            .live_nodes()
            .is_some_and(|nodes| nodes.iter().any(|node| node.id == id))
            && !self
                .workspace
                .state
                .expanded_nodes()
                .iter()
                .any(|node| node.id == id)
    }

    /// Edit `id`, a node only the running game holds, with `write`, and send
    /// the game `named`, the part of the node the edit names, then each
    /// other part it changed.
    pub(in crate::session) fn edit_running_node(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        write: impl FnOnce(&mut EditorState) -> Result<(), EditorStateError>,
    ) -> EditorCommandResult {
        match self.write_running_node(id, named, write) {
            Ok(()) => EditorCommandResult::succeeded(
                "Edited the running node.",
                "play",
                vec![EditorRefreshHint::Inspector],
            ),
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

    fn write_running_node(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        write: impl FnOnce(&mut EditorState) -> Result<(), EditorStateError>,
    ) -> Result<(), String> {
        if !self.play.is_runtime_active() {
            return Err("no play session is active".to_string());
        }
        // The Inspector reads the node it shows whole; the rest of the
        // running world the editor holds only in outline.
        let node = self
            .play
            .inspected_live_node(id)
            .cloned()
            .or_else(|| match named.as_ref() {
                Some(LiveNodeEdit::Name) => self
                    .play
                    .live_nodes()?
                    .iter()
                    .find(|node| node.id == id)
                    .cloned(),
                _ => None,
            })
            .ok_or_else(|| "the running node is not loaded yet".to_string())?;
        let mut state = self.workspace.state.for_running_node(node);
        let before = state
            .node_data_for_live_edit(id)
            .map_err(|error| error.to_string())?;
        write(&mut state).map_err(|error| error.to_string())?;
        let after = state
            .node_data_for_live_edit(id)
            .map_err(|error| error.to_string())?;
        for edit in live_edits(named, &before, &after) {
            self.play.apply_node(&after, &edit)?;
        }
        Ok(())
    }
}
