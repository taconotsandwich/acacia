use std::collections::HashSet;

use acacia_api_desc::ComponentDimension;

use super::component_tables::seed_script_table;
use super::console::ConsoleEntry;
use super::node_validation::{attached_script_key, normalize_script_name};
use super::reference_field_commands::ReferenceFieldOwner;
use super::requirements::with_requirements;
use super::{EditorState, EditorStateError, component_attaches_to, dimension_label};

impl EditorState {
    pub fn attach_script_to_selected_node(&mut self, script_name: &str) -> Result<(), EditorStateError> {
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

    /// Attach a compiled script by its manifest full name to a specific node,
    /// mirroring [`Self::attach_component_to_node`]. The serialized node script
    /// key is the same full name the runtime factory registers.
    pub fn attach_script_to_node(&mut self, node_id: &str, script_name: &str) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        let script_name = self.resolve_script_behavior_name(&script_name)?;
        // A node instance's root and members are expanded from its source, so
        // what they hold is the source's node with the instance's overrides.
        let (instance, node) = self.resolve_owner_attach_target(node_id)?;

        // Enforce the script attach rule even off the picker path. A `general`
        // script attaches anywhere; an `AcaciaScript2D`/`AcaciaScript3D` needs a
        // matching node.
        let node_dim = node.dimension();
        let required = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(&script_name))
            .map(|behavior| behavior.descriptor.dimension);
        if let Some(required) = required
            && !component_attaches_to(required, node_dim)
        {
            let label_name = node.label_for_status();
            let reason = match required {
                ComponentDimension::Requires2D => "this script requires a 2D node",
                ComponentDimension::Requires3D => "this script requires a 3D node",
                // `Any` always passes `component_attaches_to`, so it never
                // reaches this branch; keep the match exhaustive.
                ComponentDimension::Any => "this script cannot attach here",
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

        if node.scripts.contains_key(&script_name) {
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
        let behavior = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(&script_name))
            .cloned();
        let seed = behavior.as_ref().map(seed_script_table).unwrap_or_default();

        let mut next_node = node.clone();
        next_node
            .scripts
            .insert(script_name.clone(), acacia_binary::Value::Table(seed));
        // What the script requires and the node lacks goes on in this same
        // command, so one undo takes the script and its requirements off again.
        let added = match &behavior {
            Some(behavior) => self.add_missing_requirements(&mut next_node, &behavior.descriptor)?,
            None => Vec::new(),
        };
        let label_name = node.label_for_status();
        self.commit_owner_attach(
            node_id,
            instance,
            &node,
            next_node,
            ReferenceFieldOwner::Script(&script_name),
            format!("Attach script {script_name} to {label_name}"),
            format!(
                "Attached script {script_name} to {label_name}{}.",
                with_requirements(&added)
            ),
        )
    }

    /// Detach a previously attached C# script from a node by exact script key.
    pub fn detach_script_from_node(&mut self, node_id: &str, script_name: &str) -> Result<(), EditorStateError> {
        let script_name = normalize_script_name(script_name)?;
        self.refuse_removal_while_required(node_id, &script_name)?;
        if self.try_detach_instance_script_with_reference_graph(node_id, &script_name)? {
            return Ok(());
        }
        let index = self.resolve_world_node_index(node_id)?;

        let Some(attached_key) = attached_script_key(&self.nodes[index], &script_name) else {
            return Err(EditorStateError::UnknownScript { script: script_name });
        };

        let mut next_node = self.nodes[index].clone();
        next_node.scripts.remove(&attached_key);
        let label_name = self.nodes[index].label_for_status();
        self.commit_world_owner_edit(
            node_id,
            index,
            next_node,
            ReferenceFieldOwner::Script(&attached_key),
            format!("Detach script {attached_key} from {label_name}"),
            format!("Detached script {attached_key} from {label_name}."),
        )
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
            .filter(|behavior| !attached.iter().any(|name| behavior.is_named(name)))
            .map(|behavior| behavior.full_name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn resolve_script_behavior_name(&self, script_name: &str) -> Result<String, EditorStateError> {
        if let Some(behavior) = self
            .script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(script_name))
        {
            return Ok(behavior.full_name.clone());
        }
        if let Some(reason) = &self.script_behavior_discovery_error {
            return Err(EditorStateError::ScriptBehaviorDiscoveryUnavailable(reason.clone()));
        }

        Err(EditorStateError::MissingScriptBehavior(script_name.to_string()))
    }
}
