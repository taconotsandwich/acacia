use std::collections::HashSet;

use acacia_node::{component_table_enabled, set_component_table_enabled};

use super::command_state::{EditorCommand, SelectionState};
use super::component_tables::seed_script_table;
use super::console::ConsoleEntry;
use super::field_values::invalid_script_field;
use super::node_validation::{attached_script_key, normalize_script_name};
use super::script_model::{script_attaches_to, ScriptAttachRule, ScriptBehaviorEntry};
use super::{dimension_label, EditorState, EditorStateError};

impl EditorState {
    pub fn attach_script_to_selected_node(
        &mut self,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before attaching a script.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.attach_script_to_node(&node_id, script_name)
    }

    /// Attach a compiled C# script by its manifest full name to a specific node,
    /// mirroring [`Self::attach_component_to_node`]. The serialized node script
    /// key is the same full name the runtime factory registers.
    pub fn attach_script_to_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let script_name = self.resolve_script_behavior_name(&script_name)?;
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        // Enforce the script attach rule even off the picker path. A `general`
        // script attaches anywhere; an `AcaciaScript2D`/`AcaciaScript3D` needs a
        // matching node.
        let node_dim = self.nodes[index].dimension();
        let rule = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.full_name == script_name)
            .map(ScriptBehaviorEntry::attach_rule);
        if let Some(rule) = rule {
            if !script_attaches_to(rule, node_dim) {
                let label_name = self.nodes[index].label_for_status();
                let reason = match rule {
                    ScriptAttachRule::Requires2D => "this script requires a 2D node",
                    ScriptAttachRule::Requires3D => "this script requires a 3D node",
                    // `Anywhere` always passes `script_attaches_to`, so it never
                    // reaches this branch; keep the match exhaustive.
                    ScriptAttachRule::Anywhere => "this script cannot attach here",
                };
                self.console_entries.push(ConsoleEntry::warn(
                    format!(
                        "Cannot attach script {script_name} to {label_name} ({} node): {reason}.",
                        dimension_label(node_dim)
                    ),
                    "inspector",
                ));
                return Err(EditorStateError::ScriptDimensionMismatch {
                    script: script_name.clone(),
                    node: label_name,
                    node_dim: dimension_label(node_dim),
                    reason,
                });
            }
        }

        if self.nodes[index].scripts.contains_key(&script_name) {
            self.console_entries.push(ConsoleEntry::info(
                format!("Script {script_name} is already attached."),
                "inspector",
            ));
            return Ok(());
        }

        // Seed the script's table with its descriptor defaults so the inspector
        // shows authored starting values immediately, rather than an empty table
        // (the old behaviour, where every field read as its type default and
        // properties could only be authored by hand-editing the node file). Only
        // fields that carry a default are written; a field with no default is
        // omitted, and the renderer falls back to the field-type default for it.
        // The whole seeded table is captured by the undo command below, so undo
        // reverts the attach including these values.
        let seed = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.full_name == script_name)
            .map(seed_script_table)
            .unwrap_or_default();

        let mut next_node = self.nodes[index].clone();
        next_node
            .scripts
            .insert(script_name.clone(), acacia_binary::Value::Table(seed));
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| invalid_script_field(&script_name, "", "", message))?;
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Attached script {script_name} to {label_name}.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Attach script {script_name} to {label_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Detach a previously attached C# script from a node by exact script key.
    pub fn detach_script_from_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        if self.try_detach_instance_script_with_reference_graph(node_id, &script_name)? {
            return Ok(());
        }
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let Some(attached_key) = attached_script_key(&self.nodes[index], &script_name) else {
            return Err(EditorStateError::UnknownScript {
                script: script_name,
            });
        };

        let mut next_node = self.nodes[index].clone();
        next_node.scripts.remove(&attached_key);
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| invalid_script_field(&attached_key, "", "", message))?;
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Detached script {attached_key} from {label_name}.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Detach script {attached_key} from {label_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_script_enabled_on_node(
        &mut self,
        node_id: &str,
        script_name: &str,
        enabled: bool,
    ) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        let Some(attached_key) = attached_script_key(&self.nodes[index], &script_name) else {
            return Err(EditorStateError::UnknownScript {
                script: script_name,
            });
        };

        let Some(current_table) = self.nodes[index]
            .scripts
            .get(&attached_key)
            .and_then(acacia_binary::Value::as_table)
        else {
            return Err(EditorStateError::InvalidScriptTable {
                script: attached_key,
            });
        };
        if component_table_enabled(current_table) == enabled {
            return Ok(());
        }

        let mut next_node = self.nodes[index].clone();
        let Some(next_table) = next_node
            .scripts
            .get_mut(&attached_key)
            .and_then(acacia_binary::Value::as_table_mut)
        else {
            return Err(EditorStateError::InvalidScriptTable {
                script: attached_key,
            });
        };
        set_component_table_enabled(next_table, enabled);
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = if enabled {
            format!("Enabled script {attached_key} on {label_name}.")
        } else {
            format!("Disabled script {attached_key} on {label_name}.")
        };

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: if enabled {
                format!("Enable script {attached_key} on {label_name}")
            } else {
                format!("Disable script {attached_key} on {label_name}")
            },
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// List compiled script types that can still be attached to the given
    /// node (i.e. not already present in the node's `scripts` table), sorted.
    pub fn attachable_scripts(&self, node_id: &str) -> Vec<String> {
        let attached: HashSet<&str> = self
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.scripts.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let mut names: Vec<String> = self
            .script_behaviors
            .iter()
            .filter(|behavior| !attached.contains(behavior.full_name.as_str()))
            .map(|behavior| behavior.full_name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn resolve_script_behavior_name(&self, script_name: &str) -> Result<String, EditorStateError> {
        if let Some(reason) = &self.script_behavior_discovery_error {
            return Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(
                reason.clone(),
            ));
        }
        if let Some(behavior) = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.full_name == script_name)
        {
            return Ok(behavior.full_name.clone());
        }

        Err(EditorStateError::MissingScriptBehavior(
            script_name.to_string(),
        ))
    }
}
