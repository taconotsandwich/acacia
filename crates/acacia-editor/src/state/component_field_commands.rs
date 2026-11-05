use std::path::Path;

use acacia_api_desc::FieldType;

use super::classification_fields::validate_tags;
use super::command_state::EditorCommand;
use super::component_tables::ensure_component_table;
use super::console::ConsoleEntry;
use super::field_hints::clamp_to_range;
use super::field_path::{
    ComponentArrayOp, FieldPathSeg, array_at_path, default_value_for_type, parse_field_path,
    resolve_leaf_type, set_field_path_value,
};
use super::field_values::{invalid_component_input, parse_component_field_value};
use super::{EditorState, EditorStateError};

impl EditorState {
    pub fn set_selected_node_component_field(
        &mut self,
        component: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing components.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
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
        let segments = parse_field_path(field).ok_or_else(|| {
            invalid_component_input(component, field, value, "malformed field path")
        })?;
        let nested = segments.len() > 1;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_component_input(
                component,
                field,
                value,
                "field path must start with a field name",
            ));
        };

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

        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let parsed = {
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
            let leaf_ty = resolve_leaf_type(root_ty, &segments[1..]).ok_or_else(|| {
                invalid_component_input(
                    component,
                    field,
                    value,
                    "field path does not match the component's shape",
                )
            })?;
            let parsed = build(leaf_ty)?;
            clamp_to_range(&descriptor.fields, &segments, parsed)
        };

        let mut next_node = self.nodes[index].clone();
        {
            let table = ensure_component_table(&mut next_node.components, component);
            if !nested && table.get(&root_field) == Some(&parsed) {
                return Ok(());
            }
            set_field_path_value(table, &segments, parsed)
                .map_err(|message| invalid_component_input(component, field, value, message))?;
        }
        // A whole-array write reaches the tag list too, which only holds
        // registered tags; slot edits check the same on their own path.
        if let Some(stored) = next_node.components.get(component) {
            validate_tags(Path::new(&self.project_path), component, stored)?;
        }
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {component}.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} {component}.{field}"),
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
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing components.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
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
            return self.mutate_node_component_reference_collection(
                node_id,
                component,
                path,
                &element_ty,
                op,
            );
        }
        if self.expansion.contains_key(node_id) {
            return Err(invalid_component_input(
                component,
                path,
                "",
                "array editing on node instances is not supported yet",
            ));
        }
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let mut next_node = self.nodes[index].clone();
        {
            let table = ensure_component_table(&mut next_node.components, component);
            let array = array_at_path(table, &segments)
                .map_err(|message| invalid_component_input(component, path, "", message))?;
            match op {
                ComponentArrayOp::Insert => array.push(default_value_for_type(&element_ty)),
                ComponentArrayOp::Remove(i) => {
                    if i >= array.len() {
                        return Err(invalid_component_input(
                            component,
                            path,
                            "",
                            "array index out of bounds",
                        ));
                    }
                    array.remove(i);
                }
                ComponentArrayOp::Move { from, to } => {
                    if from >= array.len() || to >= array.len() {
                        return Err(invalid_component_input(
                            component,
                            path,
                            "",
                            "array index out of bounds",
                        ));
                    }
                    let value = array.remove(from);
                    array.insert(to, value);
                }
            }
        }
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} {component}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} {component}.{path}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
