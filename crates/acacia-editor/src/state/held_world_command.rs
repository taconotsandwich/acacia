//! Holding one world command back before it runs, so the session can show it
//! to component editor hooks, let them refuse it or add their own field edits
//! to it, and only then run it as one undo step.

use std::collections::HashMap;

use super::command_state::EditorCommand;
use super::component_tables::seed_script_table;
use super::field_path::set_field_path_value;
use super::node_instances::{ExpansionMeta, build_expansion};
use super::{EditorState, EditorStateError, Node};

/// Whether the next world command runs or is held back.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum WorldHold {
    #[default]
    Off,
    /// The next world command is held instead of run.
    Armed,
    Held(Box<EditorCommand>),
}

/// A world command the state was asked to run and held back instead.
#[derive(Debug)]
pub(crate) struct HeldWorldCommand {
    command: EditorCommand,
    /// The world the command finds and the one it leaves, node instances
    /// expanded, so a script on an instance's member shows as it does in
    /// the world.
    before: Vec<Node>,
    after: Vec<Node>,
    /// Where each node of `after` that an instance holds comes from.
    expansion: HashMap<String, ExpansionMeta>,
}

/// A script on one node whose table a held command changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HeldScriptChange {
    pub(crate) node_id: String,
    /// The script's full name, its key in the node's scripts.
    pub(crate) script: String,
    /// The command attaches the script rather than edits it.
    pub(crate) added: bool,
}

impl HeldWorldCommand {
    /// The authored nodes the command leaves.
    fn authored(&self) -> &[Node] {
        match &self.command {
            EditorCommand::World { after, .. } => after.nodes.as_slice(),
            _ => &[],
        }
    }

    fn authored_mut(&mut self) -> &mut [Node] {
        match &mut self.command {
            EditorCommand::World { after, .. } => after.nodes.as_mut_slice(),
            _ => &mut [],
        }
    }

    /// The scripts this command attaches or whose tables it changes, in node
    /// order.
    pub(crate) fn script_changes(&self) -> Vec<HeldScriptChange> {
        let mut changes = Vec::new();
        for node in &self.after {
            let previous = self.before.iter().find(|candidate| candidate.id == node.id);
            for (script, table) in &node.scripts {
                let old = previous.and_then(|previous| previous.scripts.get(script));
                if old != Some(table) {
                    changes.push(HeldScriptChange {
                        node_id: node.id.clone(),
                        script: script.clone(),
                        added: old.is_none(),
                    });
                }
            }
        }
        changes
    }
}

impl EditorState {
    /// Hold the next world command instead of running it, until
    /// [`Self::take_held_world_command`]. A non-world command still runs; a
    /// second command after a held one runs both and ends the hold.
    pub(crate) fn hold_next_world_command(&mut self) {
        self.history.hold = WorldHold::Armed;
    }

    /// End the hold, handing back the command it caught, if any.
    pub(crate) fn take_held_world_command(&mut self) -> Option<HeldWorldCommand> {
        let WorldHold::Held(command) = std::mem::take(&mut self.history.hold) else {
            return None;
        };
        // The command has not run, so the world still shows what it finds.
        let mut held = HeldWorldCommand {
            command: *command,
            before: self.expanded_nodes.to_vec(),
            after: Vec::new(),
            expansion: HashMap::new(),
        };
        self.expand_held(&mut held);
        Some(held)
    }

    /// Expand the world `held` leaves. Where that fails it shows the
    /// authored nodes; running the command reports the failure.
    fn expand_held(&mut self, held: &mut HeldWorldCommand) {
        let authored = held.authored();
        let (after, expansion) = match build_expansion(
            authored,
            &self.project_path,
            &mut self.node_asset_sources,
            self.component_manifest.as_ref(),
            &self.script_behaviors,
            &self.failed_loads,
        ) {
            Ok(expansion) => (expansion.nodes, expansion.meta),
            Err(_) => (authored.to_vec(), HashMap::new()),
        };
        held.after = after;
        held.expansion = expansion;
    }

    /// Run a held command as one undo step.
    pub(crate) fn run_held_world_command(&mut self, held: HeldWorldCommand) {
        self.execute_command(held.command);
    }

    /// Route `command` through the hold: catch it, or run what the hold
    /// caught before it. Returns the command still to run.
    pub(super) fn hold_world_command(&mut self, command: EditorCommand) -> Option<EditorCommand> {
        match std::mem::take(&mut self.history.hold) {
            WorldHold::Armed if matches!(command, EditorCommand::World { .. }) => {
                self.history.hold = WorldHold::Held(Box::new(command));
                None
            }
            WorldHold::Armed => {
                self.history.hold = WorldHold::Armed;
                Some(command)
            }
            WorldHold::Held(held) => {
                self.run_command(*held);
                Some(command)
            }
            WorldHold::Off => Some(command),
        }
    }

    /// The fields of `script` on `node_id` as the held command leaves them:
    /// the script's descriptor defaults overlaid with its stored table.
    pub(crate) fn held_script_values(
        &self,
        held: &HeldWorldCommand,
        node_id: &str,
        script: &str,
    ) -> Option<acacia_binary::Table> {
        self.script_values_in(&held.after, node_id, script)
    }

    /// The fields of `script` on `node_id` as the world shows them, the
    /// same way.
    pub(crate) fn script_values(&self, node_id: &str, script: &str) -> Option<acacia_binary::Table> {
        self.script_values_in(&self.expanded_nodes, node_id, script)
    }

    fn script_values_in(&self, nodes: &[Node], node_id: &str, script: &str) -> Option<acacia_binary::Table> {
        let stored = nodes
            .iter()
            .find(|node| node.id == node_id)?
            .scripts
            .get(script)?
            .as_table()?;
        let mut values = self
            .find_script_behavior(script)
            .map(seed_script_table)
            .unwrap_or_default();
        values.extend(stored.iter().map(|(key, value)| (key.clone(), value.clone())));
        Some(values)
    }

    /// Set fields of `script` on `node_id` inside the held command. Either all
    /// of them apply or none does. On a node instance's root or member they
    /// are overrides of the instance.
    pub(crate) fn edit_held_script(
        &mut self,
        held: &mut HeldWorldCommand,
        node_id: &str,
        script: &str,
        edits: &[crate::session::ComponentFieldEdit],
    ) -> Result<(), EditorStateError> {
        use crate::session::ComponentFieldEditValue;
        let node = held
            .after
            .iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let mut next = node.clone();
        {
            let table = next
                .scripts
                .get_mut(script)
                .and_then(acacia_binary::Value::as_table_mut)
                .ok_or_else(|| EditorStateError::UnknownScript {
                    script: script.to_string(),
                })?;
            for edit in edits {
                let parsed = match &edit.value {
                    ComponentFieldEditValue::Text(value) => {
                        self.parse_script_field_edit(table, script, &edit.path, value)?
                    }
                    ComponentFieldEditValue::Json(value) => {
                        self.parse_script_json_edit(script, &edit.path, value)?
                    }
                };
                if parsed.segments.len() > 1
                    && let Some(behavior) = self.find_script_behavior(script)
                {
                    super::script_field_defaults::materialize_field_path(
                        table,
                        &behavior.descriptor.fields,
                        &parsed.segments,
                    )
                    .map_err(|message| {
                        super::field_values::invalid_script_field(script, &edit.path, "", message)
                    })?;
                }
                set_field_path_value(table, &parsed.segments, parsed.value)
                    .map_err(|message| super::field_values::invalid_script_field(script, &edit.path, "", message))?;
            }
        }
        next.refresh_inspector_fields();
        if held.expansion.contains_key(node_id) {
            let (root, overrides) =
                Self::instance_overrides_holding(held.authored(), &held.expansion, node_id, node, &next, script)?;
            let root = &mut held.authored_mut()[root];
            root.overrides = overrides;
            root.refresh_inspector_fields();
        } else {
            let node = held
                .authored_mut()
                .iter_mut()
                .find(|node| node.id == node_id)
                .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
            *node = next;
        }
        self.expand_held(held);
        Ok(())
    }
}
