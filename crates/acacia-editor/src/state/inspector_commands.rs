use std::collections::HashMap;
use std::sync::Arc;

use acacia_api_desc::{ComponentDescriptor, FieldType};

use super::command_state::{EditorCommand, SelectionState};
use super::component_tables::component_default_table;
use super::console::ConsoleEntry;
use super::field_path::default_value_for_type;
use super::field_values::invalid_component_input;
use super::node_instance_overrides::{
    prune_overrides, read_override_delta, remove_override_owner, remove_override_refs, set_override_owner_removed,
    set_override_owner_table, set_override_refs,
};
use super::node_instances::ExpansionMeta;
use super::reference_field_commands::ReferenceFieldOwner;
use super::requirements::with_requirements;
use super::{
    EditorState, EditorStateError, Node, NodeDimension, component_attaches_to, component_dimension_label,
    dimension_label,
};

impl EditorState {
    pub fn attach_component_to_node(&mut self, node_id: &str, component: &str) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        // A node instance's root and members are expanded from its source, so
        // what they hold is the source's node with the instance's overrides.
        let (instance, node) = self.resolve_owner_attach_target(node_id)?;
        // Enforce the dimension rule even when the picker filter is bypassed (a
        // direct session call, an automation, a stale UI): a `Requires2D`/
        // `Requires3D` component lands only on a matching node, and a general node
        // accepts only `Any` components.
        let node_dim = node.dimension();
        if !component_attaches_to(descriptor.dimension, node_dim) {
            let label_name = node.label_for_status();
            self.push_console_entry(ConsoleEntry::warn(
                format!(
                    "Cannot attach {} ({}) to {label_name}: a {} node accepts only {} components.",
                    descriptor.display_name,
                    component_dimension_label(descriptor.dimension),
                    dimension_label(node_dim),
                    if node_dim == NodeDimension::General {
                        "Any"
                    } else {
                        dimension_label(node_dim)
                    },
                ),
                "inspector",
            ));
            return Err(EditorStateError::ComponentDimensionMismatch {
                component: descriptor.name.clone(),
                component_dim: component_dimension_label(descriptor.dimension),
                node: label_name,
                node_dim: dimension_label(node_dim),
            });
        }
        if node.components.contains_key(&descriptor.name) {
            return Ok(());
        }

        let mut next_node = node.clone();
        next_node.components.insert(
            descriptor.name.clone(),
            acacia_binary::Value::Table(self.component_at_defaults(node_id, &descriptor)),
        );
        let added = self.add_missing_requirements(&mut next_node, &descriptor)?;
        let label_name = node.label_for_status();
        self.commit_owner_attach(
            node_id,
            instance,
            &node,
            next_node,
            ReferenceFieldOwner::Component(&descriptor.name),
            format!("Attach {} to {label_name}", descriptor.display_name),
            format!(
                "Attached {} to {label_name}{}.",
                descriptor.display_name,
                with_requirements(&added)
            ),
        )
    }

    /// What node `node_id` stores for the component of `descriptor` at its
    /// defaults. On a node instance that is an override, merged over the table
    /// of the source, which keeps every field the override leaves out. A field
    /// the source sets and the component leaves unset is cleared with the empty
    /// value of its type; a number, a table or any other type without one keeps
    /// the source's value.
    pub(super) fn component_at_defaults(
        &self,
        node_id: &str,
        descriptor: &ComponentDescriptor,
    ) -> acacia_binary::Table {
        let mut table = component_default_table(descriptor);
        let source = self
            .expansion
            .get(node_id)
            .and_then(|meta| meta.source_baseline_components.get(&descriptor.name))
            .and_then(acacia_binary::Value::as_table);
        for field in &descriptor.fields {
            let has_empty_value = matches!(
                field.ty,
                FieldType::String
                    | FieldType::AssetRef { .. }
                    | FieldType::EntityRef
                    | FieldType::ComponentRef { .. }
                    | FieldType::Reference { .. }
                    | FieldType::Array { .. }
            );
            if has_empty_value
                && !table.contains_key(&field.name)
                && source.is_some_and(|source| source.contains_key(&field.name))
            {
                table.insert(field.name.clone(), default_value_for_type(&field.ty));
            }
        }
        table
    }

    /// The overrides of the node instance holding `node_id` in the world of
    /// authored `nodes` that expands as `expansion`, where the node expanded
    /// as `before`, once the node holds `after`'s components, scripts and
    /// references, with the index of the instance's root. Each component or
    /// script `after` adds or changes is no longer removed and overrides its
    /// source node with its table, or drops its override where the table is
    /// the source's again. `owner`, the component or script the change is
    /// for, names a reference table that does not serialize.
    pub(super) fn instance_overrides_holding(
        nodes: &[Arc<Node>],
        expansion: &HashMap<String, ExpansionMeta>,
        node_id: &str,
        before: &Node,
        after: &Node,
        owner: &str,
    ) -> Result<(usize, Option<acacia_binary::Table>), EditorStateError> {
        let meta = &expansion[node_id];
        let key = meta.source_node_key.as_str();
        let root = nodes
            .iter()
            .position(|node| node.id == meta.instance_root_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(meta.instance_root_id.clone()))?;
        let mut overrides = read_override_delta(nodes[root].overrides.as_ref(), &meta.instance_root_id)?;
        let sections = [
            (
                "components",
                "removed_components",
                &before.components,
                &after.components,
                &meta.source_baseline_components,
            ),
            (
                "scripts",
                "removed_scripts",
                &before.scripts,
                &after.scripts,
                &meta.source_baseline_scripts,
            ),
        ];
        for (section, removed, held, holds, source) in sections {
            for (name, value) in holds {
                if held.get(name) == Some(value) {
                    continue;
                }
                set_override_owner_removed(&mut overrides, key, removed, name, false);
                let table = value.as_table().cloned().unwrap_or_default();
                if source.get(name).and_then(acacia_binary::Value::as_table) == Some(&table) {
                    remove_override_owner(&mut overrides, key, section, name);
                } else {
                    set_override_owner_table(&mut overrides, key, section, name, table);
                }
            }
        }
        if after.refs != before.refs {
            if after.refs == meta.source_baseline_refs {
                remove_override_refs(&mut overrides, key);
            } else {
                let refs = acacia_binary::to_value(&after.refs).map_err(|error| {
                    invalid_component_input(owner, "", "", format!("serialized-reference override: {error}"))
                })?;
                set_override_refs(&mut overrides, key, refs);
            }
        }
        prune_overrides(&mut overrides);
        Ok((root, (!overrides.is_empty()).then_some(overrides)))
    }

    pub fn remove_component_from_node(&mut self, node_id: &str, component: &str) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        self.refuse_removal_while_required(node_id, &descriptor.name)?;
        if self.try_remove_instance_component_with_reference_graph(node_id, &descriptor.name)? {
            return Ok(());
        }
        let index = self.resolve_world_node_index(node_id)?;
        if !self.nodes[index].components.contains_key(&descriptor.name) {
            return Err(EditorStateError::ComponentNotAttached(descriptor.name));
        }

        let mut next_node = Node::clone(&self.nodes[index]);
        next_node.components.remove(&descriptor.name);
        let label_name = self.nodes[index].label_for_status();
        self.commit_world_owner_edit(
            node_id,
            index,
            next_node,
            ReferenceFieldOwner::Component(&descriptor.name),
            format!("Remove {} from {label_name}", descriptor.display_name),
            format!("Removed {} from {label_name}.", descriptor.display_name),
        )
    }

    pub fn reset_component_on_node(&mut self, node_id: &str, component: &str) -> Result<(), EditorStateError> {
        let descriptor = self
            .find_component_descriptor(component)
            .cloned()
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let defaults = self.component_at_defaults(node_id, &descriptor);
        if self.try_reset_instance_component_with_reference_graph(node_id, &descriptor.name, defaults.clone())? {
            return Ok(());
        }
        let index = self.resolve_world_node_index(node_id)?;
        if !self.nodes[index].components.contains_key(&descriptor.name) {
            return Err(EditorStateError::ComponentNotAttached(descriptor.name.clone()));
        }

        let mut next_node = Node::clone(&self.nodes[index]);
        next_node
            .components
            .insert(descriptor.name.clone(), acacia_binary::Value::Table(defaults));
        let label_name = self.nodes[index].label_for_status();
        self.commit_world_owner_edit(
            node_id,
            index,
            next_node,
            ReferenceFieldOwner::Component(&descriptor.name),
            format!("Reset {} on {label_name}", descriptor.display_name),
            format!("Reset {} on {label_name}.", descriptor.display_name),
        )
    }

    pub(super) fn resolve_owner_attach_target(&mut self, node_id: &str) -> Result<(bool, Node), EditorStateError> {
        let instance = self.expansion.contains_key(node_id);
        let nodes = if instance { &self.expanded_nodes } else { &self.nodes };
        let Some(node) = nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| (**node).clone())
        else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        Ok((instance, node))
    }

    pub(super) fn resolve_world_node_index(&mut self, node_id: &str) -> Result<usize, EditorStateError> {
        if let Some(index) = self.nodes.iter().position(|node| node.id == node_id) {
            return Ok(index);
        }
        self.push_console_entry(ConsoleEntry::warn(
            format!("Node '{node_id}' no longer exists."),
            "inspector",
        ));
        Err(EditorStateError::InvalidNodeId(node_id.to_string()))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn commit_owner_attach(
        &mut self,
        node_id: &str,
        instance: bool,
        before_node: &Node,
        mut next_node: Node,
        owner: ReferenceFieldOwner<'_>,
        label: String,
        viewport_status: String,
    ) -> Result<(), EditorStateError> {
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid("", "", message))?;
        next_node.refresh_inspector_fields();

        let mut after = self.current_world_state();
        if instance {
            let (root, overrides) = Self::instance_overrides_holding(
                &self.nodes,
                &self.expansion,
                node_id,
                before_node,
                &next_node,
                owner.name(),
            )?;
            Arc::make_mut(&mut after.nodes[root]).overrides = overrides;
            Arc::make_mut(&mut after.nodes[root]).refresh_inspector_fields();
        } else {
            let index = self
                .nodes
                .iter()
                .position(|node| node.id == node_id)
                .expect("the node was found among the world's nodes");
            after.nodes[index] = Arc::new(next_node);
        }
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = viewport_status;

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub(super) fn commit_world_owner_edit(
        &mut self,
        node_id: &str,
        index: usize,
        mut next_node: Node,
        owner: ReferenceFieldOwner<'_>,
        label: String,
        viewport_status: String,
    ) -> Result<(), EditorStateError> {
        self.sweep_unreachable_references(&mut next_node)
            .map_err(|message| owner.invalid("", "", message))?;
        next_node.refresh_inspector_fields();

        let mut after = self.current_world_state();
        after.nodes[index] = Arc::new(next_node);
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = viewport_status;

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
