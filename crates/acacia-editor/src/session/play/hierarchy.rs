use std::sync::Arc;

use uuid::Uuid;

use super::instance::PlayInstance;
use crate::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{ConsoleEntry, Node};

impl PlayInstance {
    pub(super) fn delete_nodes(&mut self, ids: &[Uuid]) -> Result<(), String> {
        if !self.state.is_active() {
            return Err("No active play session.".to_string());
        }
        let result = self
            .backend
            .as_mut()
            .ok_or_else(|| "No play backend is installed.".to_string())?
            .delete_nodes(ids)
            .map_err(|error| error.to_string());
        self.world_may_change();
        result
    }

    pub(super) fn duplicate_nodes(&mut self, ids: &[Uuid]) -> Result<Vec<Uuid>, String> {
        if !self.state.is_active() {
            return Err("No active play session.".to_string());
        }
        let result = self
            .backend
            .as_mut()
            .ok_or_else(|| "No play backend is installed.".to_string())?
            .duplicate_nodes(ids)
            .map_err(|error| error.to_string());
        self.world_may_change();
        result
    }
}

impl EditorSession {
    pub(in crate::session) fn delete_play_nodes(&mut self, ids: &[&str]) -> EditorCommandResult {
        let ids = match node_ids(ids) {
            Ok(ids) => ids,
            Err(error) => return self.play_hierarchy_failed("Delete", error),
        };
        if ids.is_empty() {
            return EditorCommandResult::no_op("No nodes deleted.", "world nodes", Vec::new());
        }
        match self.play.focused_mut().delete_nodes(&ids) {
            Ok(()) => self.play_hierarchy_applied("Deleted running nodes.", &[]),
            Err(error) => self.play_hierarchy_failed("Delete", error),
        }
    }

    pub(in crate::session) fn duplicate_play_nodes(&mut self, ids: &[&str]) -> (EditorCommandResult, Vec<String>) {
        let ids = match node_ids(ids) {
            Ok(ids) => ids,
            Err(error) => return (self.play_hierarchy_failed("Duplicate", error), Vec::new()),
        };
        if ids.is_empty() {
            return (
                EditorCommandResult::no_op("No nodes duplicated.", "world nodes", Vec::new()),
                Vec::new(),
            );
        }
        match self.play.focused_mut().duplicate_nodes(&ids) {
            Ok(copies) => {
                let copies: Vec<String> = copies.into_iter().map(|id| id.to_string()).collect();
                let result = self.play_hierarchy_applied("Duplicated running nodes.", &copies);
                (result, copies)
            }
            Err(error) => (self.play_hierarchy_failed("Duplicate", error), Vec::new()),
        }
    }

    /// The nodes of the focused game, read from it now. A game that does not
    /// answer has none, and the Console says why.
    pub(super) fn read_running_nodes(&mut self) -> Arc<Vec<Arc<Node>>> {
        match self.play.focused_mut().refresh_world() {
            Ok(_) => self.play.focused().live_nodes().unwrap_or_default(),
            Err(error) => {
                self.push_console_entry(ConsoleEntry::warn(error.to_string(), "play"));
                Default::default()
            }
        }
    }

    fn play_hierarchy_applied(&mut self, message: &str, selected: &[String]) -> EditorCommandResult {
        let running = self.read_running_nodes();
        self.workspace.state.set_running_node_selection(selected, &running);
        self.reconcile_presentation_selection();
        EditorCommandResult::succeeded(message, "world nodes", hierarchy_refresh())
    }

    fn play_hierarchy_failed(&mut self, action: &str, error: String) -> EditorCommandResult {
        let message = format!("{action} failed: {error}");
        self.workspace.state.report_error(&message, "play");
        EditorCommandResult::failed(
            message,
            "world nodes",
            EditorCommandErrorKind::State,
            hierarchy_refresh(),
        )
    }
}

fn node_ids(ids: &[&str]) -> Result<Vec<Uuid>, String> {
    ids.iter()
        .map(|id| {
            id.parse::<Uuid>()
                .map_err(|error| format!("invalid node id '{id}': {error}"))
        })
        .collect()
}

fn hierarchy_refresh() -> Vec<EditorRefreshHint> {
    vec![
        EditorRefreshHint::World,
        EditorRefreshHint::Inspector,
        EditorRefreshHint::Console,
    ]
}
