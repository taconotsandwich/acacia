//! What an authoring action did to the world the running game holds. The
//! game gets each part of a node the action changed, the way it gets the one
//! part a field edit names, so an action that also adds a component's
//! requirements, or reverts the overrides of a whole node instance, reaches
//! every node and part it changed.

use std::collections::HashMap;

use acacia_binary::Value;
use acacia_node::{NodeData, component_fields_without_metadata, component_table_enabled};
use uuid::Uuid;

use crate::play::LiveNodeEdit;
use crate::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{ConsoleEntry, DISABLED_COMPONENT_KEY, EditorState};

/// The authored world's nodes before an action, by id.
struct WorldBeforeAction(HashMap<Uuid, NodeData>);

impl EditorSession {
    /// Do `action` to the authored world, and send the running game what it
    /// changed: `named`, the part of node `id` the action names, then each
    /// part of a node it changed.
    pub(crate) fn acting_on_game(
        &mut self,
        id: &str,
        named: Option<LiveNodeEdit>,
        action: impl FnOnce(&mut Self) -> EditorCommandResult,
    ) -> EditorCommandResult {
        let before = self.world_before_action();
        let mut result = action(self);
        self.push_action_to_game(before, id, named, &mut result);
        result
    }

    /// The authored world before an action, while a game runs that what the
    /// action changes must reach.
    fn world_before_action(&self) -> Option<WorldBeforeAction> {
        self.play.focused().has_active_backend().then(|| {
            WorldBeforeAction(
                authored_nodes(&self.workspace.state)
                    .map(|node| (node.id, node))
                    .collect(),
            )
        })
    }

    /// Send the running game what an action that `result` reports did since
    /// `before`: `named`, the part of node `id` the action names, then each
    /// part of a node it changed. The named part goes whether or not the
    /// authored node changed there, since the game may have changed it.
    fn push_action_to_game(
        &mut self,
        before: Option<WorldBeforeAction>,
        id: &str,
        named: Option<LiveNodeEdit>,
        result: &mut EditorCommandResult,
    ) {
        let Some(WorldBeforeAction(before)) = before.filter(|_| result.is_success()) else {
            return;
        };
        let id = id.parse::<Uuid>().ok();
        let after: Vec<NodeData> = authored_nodes(&self.workspace.state).collect();
        let mut failures = Vec::new();
        for node in &after {
            let Some(old) = before.get(&node.id) else {
                continue;
            };
            let named = named.clone().filter(|_| Some(node.id) == id);
            for edit in live_edits(named, old, node) {
                if let Err(error) = self.play.focused_mut().apply_node(node, &edit) {
                    failures.push(format!("Live edit skipped: {error}"));
                }
            }
        }
        if failures.is_empty() {
            return;
        }
        for error in failures {
            self.push_console_entry(ConsoleEntry::warn(error, "play"));
        }
        result.extend_refresh([EditorRefreshHint::Console]);
    }
}

/// The authored world's nodes as play entered them, node instances expanded.
fn authored_nodes(state: &EditorState) -> impl Iterator<Item = NodeData> + '_ {
    state
        .expanded_nodes()
        .iter()
        .filter_map(|node| node.to_node_data().ok())
}

/// The edits that take a running node authored as `before` to `after`:
/// `named` first, then one for each other part that differs.
pub(in crate::session) fn live_edits(
    named: Option<LiveNodeEdit>,
    before: &NodeData,
    after: &NodeData,
) -> Vec<LiveNodeEdit> {
    let mut edits: Vec<LiveNodeEdit> = named.into_iter().collect();
    for edit in changed_parts(before, after) {
        if !edits.contains(&edit) {
            edits.push(edit);
        }
    }
    edits
}

/// One edit for each part of a node that differs between `before` and
/// `after`. A node's parent and order belong to the Hierarchy, and its
/// instance link and overrides only to authoring, so none of them is a part.
fn changed_parts(before: &NodeData, after: &NodeData) -> Vec<LiveNodeEdit> {
    let mut edits = Vec::new();
    if before.name != after.name {
        edits.push(LiveNodeEdit::Name);
    }
    let disabled = |node: &NodeData| node.components.contains_key(DISABLED_COMPONENT_KEY);
    if disabled(before) != disabled(after) {
        edits.push(LiveNodeEdit::Active);
    }
    if before.transform_3d != after.transform_3d || before.transform_2d != after.transform_2d {
        edits.push(LiveNodeEdit::Transform);
    }
    for (key, value) in &after.components {
        if key == DISABLED_COMPONENT_KEY {
            continue;
        }
        let Some(old) = before.components.get(key) else {
            edits.push(LiveNodeEdit::ComponentFields(key.clone()));
            continue;
        };
        if old == value {
            continue;
        }
        let (old_fields, old_enabled) = fields_and_enabled(old);
        let (fields, enabled) = fields_and_enabled(value);
        if old_fields != fields {
            edits.push(LiveNodeEdit::ComponentFields(key.clone()));
        }
        if old_enabled != enabled {
            edits.push(LiveNodeEdit::ComponentEnabled(key.clone()));
        }
    }
    for key in before.components.keys() {
        if key != DISABLED_COMPONENT_KEY && !after.components.contains_key(key) {
            edits.push(LiveNodeEdit::ComponentRemoved(key.clone()));
        }
    }
    if before.scripts != after.scripts || before.refs != after.refs {
        edits.push(LiveNodeEdit::Scripts);
    }
    edits
}

/// A component's fields without its enable bit, and the bit.
fn fields_and_enabled(component: &Value) -> (Value, bool) {
    match component.as_table() {
        Some(table) => (
            Value::Table(component_fields_without_metadata(table)),
            component_table_enabled(table),
        ),
        None => (component.clone(), true),
    }
}

#[cfg(test)]
#[path = "../../tests/session/live_edits.rs"]
mod tests;
