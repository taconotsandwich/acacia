use std::path::Path;
use std::sync::Arc;

use acacia_api_desc::{FieldDescriptor, FieldType};

use super::classification_fields::validate_tags;
use super::command_state::EditorCommand;
use super::component_tables::ensure_component_table;
use super::console::ConsoleEntry;
use super::field_hints::clamp_and_normalize_field_value;
use super::field_kinds::{GROUP_SET, is_unsettable, is_unsettable_table};
use super::field_path::{
    ComponentArrayOp, array_at_path, default_array_element, default_value_for_field, field_path_value,
    remove_field_path_value, resolve_leaf_descriptor, resolve_leaf_type, set_field_path_value,
};
use super::field_values::{invalid_component_input, parse_component_field_value};
use super::reference_field_commands::ReferenceFieldOwner;
use super::script_field_defaults::materialize_field_path;
use super::{EditorState, EditorStateError, Node};
use acacia_editor_protocol::field_path::{FieldPathSeg, parse_field_path};

impl EditorState {
    pub(super) fn selected_node_id_or_warn(&mut self, message: &str) -> Result<String, EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.push_console_entry(ConsoleEntry::warn(message, "inspector"));
            return Err(EditorStateError::NoSelectedNode);
        }
        Ok(self.selected_node_id.clone())
    }

    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let node_id = self.selected_node_id_or_warn("Select a node before editing components.")?;
        self.set_node_component_field(&node_id, component, field, value)
    }

    pub fn set_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if let Some(result) = self.edit_classification_field(node_id, component, field, value) {
            return result;
        }
        self.write_node_component_field(node_id, component, field, Some(value), |leaf_ty| {
            parse_component_field_value(leaf_ty, value, component, field)
        })
    }

    /// Writes a value the caller builds against the field's resolved type, as
    /// the same single undoable world edit a text edit makes. Arrays and
    /// tables have no text form, so they take this path; node instances store
    /// text overrides only and refuse it.
    pub fn set_node_component_field_with(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        build: impl FnOnce(&FieldType) -> Result<acacia_binary::Value, EditorStateError>,
    ) -> Result<(), EditorStateError> {
        self.write_node_component_field(node_id, component, field, None, build)
    }

    /// `text` is the edit's text form, which instance overrides need.
    fn write_node_component_field(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        text: Option<&str>,
        build: impl FnOnce(&FieldType) -> Result<acacia_binary::Value, EditorStateError>,
    ) -> Result<(), EditorStateError> {
        let value = text.unwrap_or_default();
        let segments = parse_field_path(field)
            .ok_or_else(|| invalid_component_input(component, field, value, "malformed field path"))?;
        let nested = segments.len() > 1;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_component_input(
                component,
                field,
                value,
                "field path must start with a field name",
            ));
        };

        if let Some(text) = text.filter(|text| !text.trim().is_empty())
            && let Some(group) = self
                .find_component_descriptor(component)
                .and_then(|descriptor| resolve_leaf_descriptor(&descriptor.fields, &segments))
                .filter(|leaf| is_unsettable_table(leaf))
                .cloned()
        {
            return self.set_unset_group(node_id, component, field, &segments, &group, text);
        }

        if let Some(meta) = self.expansion.get(node_id).cloned() {
            let Some(text) = text else {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "array and table editing on node instances is not supported yet",
                ));
            };
            if nested {
                return Err(invalid_component_input(
                    component,
                    field,
                    value,
                    "nested field editing on node instances is not supported yet",
                ));
            }
            return self.set_instance_override_field(&meta, component, field, text);
        }

        let index = self.resolve_world_node_index(node_id)?;

        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        if text.is_some_and(|text| text.trim().is_empty())
            && resolve_leaf_descriptor(&descriptor.fields, &segments).is_some_and(is_unsettable)
        {
            let currently_set = self.nodes[index]
                .components
                .get(component)
                .and_then(acacia_binary::Value::as_table)
                .and_then(|table| field_path_value(table, &segments))
                .is_some();
            if !currently_set {
                return Ok(());
            }
            let mut next_node = Node::clone(&self.nodes[index]);
            if let Some(table) = next_node
                .components
                .get_mut(component)
                .and_then(acacia_binary::Value::as_table_mut)
            {
                remove_field_path_value(table, &segments);
            }
            return self.commit_world_owner_field_edit(index, next_node, component, field);
        }
        let (root_ty, parsed) = {
            let root_ty = descriptor
                .fields
                .iter()
                .find(|candidate| candidate.name == root_field)
                .ok_or_else(|| EditorStateError::UnknownComponentField {
                    component: component.to_string(),
                    field: root_field.clone(),
                })?
                .ty
                .clone();
            let leaf_ty = resolve_leaf_type(&root_ty, &segments[1..]).ok_or_else(|| {
                invalid_component_input(
                    component,
                    field,
                    value,
                    "field path does not match the component's shape",
                )
            })?;
            let parsed = build(leaf_ty)?;
            (
                root_ty.clone(),
                clamp_and_normalize_field_value(&descriptor.fields, &segments, leaf_ty, parsed),
            )
        };

        let mut next_node = Node::clone(&self.nodes[index]);
        {
            let table = ensure_component_table(&mut next_node.components, component);
            if !nested
                && table
                    .get(&root_field)
                    .map(|existing| acacia_node::normalize_component_field_value(&root_ty, existing))
                    == Some(parsed.clone())
            {
                return Ok(());
            }
            if nested {
                materialize_field_path(table, &descriptor.fields, &segments)
                    .map_err(|message| invalid_component_input(component, field, value, message))?;
            }
            set_field_path_value(table, &segments, parsed)
                .map_err(|message| invalid_component_input(component, field, value, message))?;
        }
        // A whole-array write reaches the tag list too, which only holds
        // registered tags; slot edits check the same on their own path.
        if let Some(stored) = next_node.components.get(component) {
            validate_tags(Path::new(&self.project_path), component, stored)?;
        }
        self.commit_world_owner_field_edit(index, next_node, component, field)
    }

    /// Sets `group`, a table of `component` that declares no default, on a
    /// node that leaves it unset: the table takes its settings' defaults, and
    /// a node instance stores it as an override. A group that is set keeps
    /// what it holds.
    fn set_unset_group(
        &mut self,
        node_id: &str,
        component: &str,
        field: &str,
        segments: &[FieldPathSeg],
        group: &FieldDescriptor,
        text: &str,
    ) -> Result<(), EditorStateError> {
        if text.trim() != GROUP_SET {
            return Err(invalid_component_input(
                component,
                field,
                text,
                "a group of settings is either 'Set' or empty",
            ));
        }
        if let Some(meta) = self.expansion.get(node_id).cloned() {
            if segments.len() > 1 {
                return Err(invalid_component_input(
                    component,
                    field,
                    text,
                    "nested field editing on node instances is not supported yet",
                ));
            }
            let set = self
                .expanded_nodes
                .iter()
                .find(|node| node.id == node_id)
                .and_then(|node| node.components.get(component))
                .and_then(acacia_binary::Value::as_table)
                .is_some_and(|table| table.contains_key(field));
            if set {
                return Ok(());
            }
            return self.set_instance_override_value(&meta, component, field, default_value_for_field(group));
        }
        let index = self.resolve_world_node_index(node_id)?;
        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let mut next_node = Node::clone(&self.nodes[index]);
        let table = ensure_component_table(&mut next_node.components, component);
        if field_path_value(table, segments).is_some() {
            return Ok(());
        }
        materialize_field_path(table, &descriptor.fields, segments)
            .map_err(|message| invalid_component_input(component, field, text, message))?;
        self.commit_world_owner_field_edit(index, next_node, component, field)
    }

    pub(super) fn commit_world_owner_field_edit(
        &mut self,
        index: usize,
        mut next_node: Node,
        owner: &str,
        field: &str,
    ) -> Result<(), EditorStateError> {
        next_node.refresh_inspector_fields();
        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = Arc::new(next_node);
        after.viewport_status = format!("Edited {label_name} {owner}.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} {owner}.{field}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Insert / remove / reorder an element of an array field inside the selected
    /// node's component. `path` addresses the array (e.g. `waypoints` or
    /// `groups[0].items`). Inserts append a default-valued element typed from the
    /// array's element type.
    pub fn mutate_selected_node_component_array(
        &mut self,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        let node_id = self.selected_node_id_or_warn("Select a node before editing components.")?;
        self.mutate_node_component_array(&node_id, component, path, op)
    }

    /// Insert / remove / reorder an element of an array field inside the named
    /// node's component, without changing the current selection. The selected
    /// variant delegates here after resolving the active node.
    pub fn mutate_node_component_array(
        &mut self,
        node_id: &str,
        component: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        if matches!(component, "Tags" | "acacia.core.Tags") && path == "names" {
            return self.edit_tag_array(node_id, component, op);
        }
        let segments = parse_field_path(path)
            .ok_or_else(|| invalid_component_input(component, path, "", "malformed field path"))?;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_component_input(
                component,
                path,
                "",
                "field path must start with a field name",
            ));
        };
        let element_ty = {
            let descriptor = self
                .find_component_descriptor(component)
                .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
            let root_ty = &descriptor
                .fields
                .iter()
                .find(|candidate| candidate.name == root_field)
                .ok_or_else(|| EditorStateError::UnknownComponentField {
                    component: component.to_string(),
                    field: root_field.clone(),
                })?
                .ty;
            match resolve_leaf_type(root_ty, &segments[1..]) {
                Some(FieldType::Array { element }) => (**element).clone(),
                _ => {
                    return Err(invalid_component_input(
                        component,
                        path,
                        "",
                        "field path does not point to an array",
                    ));
                }
            }
        };

        if element_ty.contains_reference() {
            return self.mutate_node_component_reference_collection(node_id, component, path, &element_ty, op);
        }
        if self.expansion.contains_key(node_id) {
            return Err(invalid_component_input(
                component,
                path,
                "",
                "array editing on node instances is not supported yet",
            ));
        }
        let index = self.resolve_world_node_index(node_id)?;

        let descriptor = self
            .find_component_descriptor(component)
            .ok_or_else(|| EditorStateError::UnknownComponent(component.to_string()))?;
        let mut next_node = Node::clone(&self.nodes[index]);
        {
            let table = ensure_component_table(&mut next_node.components, component);
            materialize_field_path(table, &descriptor.fields, &segments)
                .map_err(|message| invalid_component_input(component, path, "", message))?;
            let array = array_at_path(table, &segments)
                .map_err(|message| invalid_component_input(component, path, "", message))?;
            apply_owner_array_op(
                array,
                &descriptor.fields,
                &segments,
                &element_ty,
                ReferenceFieldOwner::Component(component),
                path,
                op,
            )?;
        }
        self.commit_world_owner_field_edit(index, next_node, component, path)
    }
}

pub(super) fn apply_owner_array_op(
    array: &mut Vec<acacia_binary::Value>,
    fields: &[FieldDescriptor],
    segments: &[FieldPathSeg],
    element_ty: &FieldType,
    owner: ReferenceFieldOwner<'_>,
    path: &str,
    op: ComponentArrayOp,
) -> Result<(), EditorStateError> {
    match op {
        ComponentArrayOp::Insert => array.push(default_array_element(fields, segments, element_ty)),
        ComponentArrayOp::Remove(i) => {
            if i >= array.len() {
                return Err(owner.invalid(path, "", "array index out of bounds"));
            }
            array.remove(i);
        }
        ComponentArrayOp::Move { from, to } => {
            if from >= array.len() || to >= array.len() {
                return Err(owner.invalid(path, "", "array index out of bounds"));
            }
            let value = array.remove(from);
            array.insert(to, value);
        }
    }
    Ok(())
}
