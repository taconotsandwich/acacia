use super::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::presentation::selection::{
    active_after_selection, compute_selection, viewport_selection_toggle,
};

impl EditorSession {
    pub fn select_node_for_context(&mut self, id: &str) -> EditorCommandResult {
        let selected = self.snapshot().selected_node_ids;
        if selected.iter().any(|node| node == id) {
            self.select_active_first(selected, id)
        } else {
            self.select_node(id)
        }
    }

    pub fn select_hierarchy_row(
        &mut self,
        id: &str,
        additive: bool,
        range: bool,
    ) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let visible = crate::presentation::hierarchy::world_hierarchy_rows(&snapshot)
            .into_iter()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        let next = compute_selection(
            id,
            additive,
            range,
            &self.presentation.hierarchy.anchor,
            &snapshot.selected_node_ids,
            &visible,
        );
        if !range {
            self.presentation.hierarchy.anchor = id.to_owned();
        }
        self.select_active_first(next, id)
    }

    /// Select what a viewport click on `picked` reaches: the nearest selection
    /// base above it first, then `picked` itself on a second click (see
    /// [`crate::state::EditorState::viewport_pick_target`]). An additive click
    /// toggles that node in the selection.
    pub fn select_viewport_pick(
        &mut self,
        picked: Option<&str>,
        additive: bool,
    ) -> EditorCommandResult {
        let target = picked.map(|id| self.workspace.state.viewport_pick_target(id));
        let picked = target.as_deref();
        if !additive {
            return match picked {
                Some(id) => self.select_node(id),
                None => self.select_nodes(&[]),
            };
        }
        let base = self.snapshot().selected_node_ids;
        let next = viewport_selection_toggle(picked, &base, true);
        if next == base {
            return EditorCommandResult::no_op("Selection unchanged.", "editor", vec![]);
        }
        self.select_active_first(next, picked.unwrap_or_default())
    }

    fn select_active_first(&mut self, ids: Vec<String>, clicked: &str) -> EditorCommandResult {
        let active = active_after_selection(&ids, clicked);
        let mut ordered = vec![active.clone()];
        ordered.extend(ids.into_iter().filter(|id| id != &active));
        self.select_nodes(&ordered)
    }

    pub fn mark_reparent_source(&mut self) -> EditorCommandResult {
        self.presentation.reparent_marked_node = self.snapshot().selected_node_id;
        EditorCommandResult::succeeded(
            "Reparent source updated.",
            "editor",
            vec![EditorRefreshHint::World],
        )
    }

    pub fn move_marked_node_into_selected(&mut self) -> EditorCommandResult {
        let target = self.snapshot().selected_node_id;
        if self.presentation.reparent_marked_node.is_empty() || target.is_empty() {
            return EditorCommandResult::no_op(
                "Select a reparent source and destination.",
                "editor",
                vec![],
            );
        }
        let source = std::mem::take(&mut self.presentation.reparent_marked_node);
        let mut result = self.reparent_node(&source, Some(&target));
        if !result.refresh_hints.contains(&EditorRefreshHint::World) {
            result.refresh_hints.push(EditorRefreshHint::World);
        }
        result
    }
}
