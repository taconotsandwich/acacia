use acacia_api_desc::FieldType;

use super::command_state::EditorCommand;
use super::console::ConsoleEntry;
use super::field_hints::clamp_to_range;
use super::field_path::{
    ComponentArrayOp, FieldPathSeg, array_at_path, default_value_for_type, parse_field_path,
    resolve_leaf_type, set_field_path_value,
};
use super::field_values::{
    invalid_script_field, parse_component_field_value, parse_script_field_value,
};
use super::script_field_defaults::{
    canonicalize_script_path, canonicalize_script_segments, find_script_field,
    materialize_script_path, normalize_script_table,
};
use super::{EditorState, EditorStateError, Node};

/// One parsed edit of a script field.
pub(super) struct ScriptFieldEdit {
    pub(super) segments: Vec<FieldPathSeg>,
    pub(super) value: acacia_binary::Value,
}

impl EditorState {
    /// Commit an inline edit to a serialized C# script field. Mirrors
    /// [`Self::set_selected_node_component_field`]: it locates the script sub-table in
    /// `node.scripts`, coerces `value` to match the existing field's TOML type,
    /// and records an undoable world command. Editing is type-preserving, so the
    /// new value never changes the field's base type (an integer stays an
    /// integer, a float stays a float). A no-op edit returns `Ok(())` without
    /// pushing a command.
    pub fn set_selected_node_script_field(
        &mut self,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing scripts.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.set_node_script_field(&node_id, script, field, value)
    }

    pub fn set_node_script_field(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let node = self.script_edit_node(node_id)?;
        let table = node
            .scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table)
            .ok_or_else(|| EditorStateError::UnknownScript {
                script: script.to_string(),
            })?;
        let edit = self.parse_script_field_edit(table, script, field, value)?;
        self.write_script_field_edit(&node, script, field, edit, value)
    }

    pub(crate) fn script_field_type(
        &self,
        script: &str,
        field: &str,
    ) -> Result<FieldType, EditorStateError> {
        let mut segments = parse_field_path(field)
            .ok_or_else(|| invalid_script_field(script, field, "", "malformed field path"))?;
        let behavior =
            self.find_script_behavior(script)
                .ok_or_else(|| EditorStateError::UnknownScript {
                    script: script.to_string(),
                })?;
        canonicalize_script_segments(&behavior.descriptor.fields, &mut segments);
        let FieldPathSeg::Key(root) = &segments[0] else {
            return Err(invalid_script_field(
                script,
                field,
                "",
                "field path must start with a field name",
            ));
        };
        let root = find_script_field(&behavior.descriptor.fields, root).ok_or_else(|| {
            EditorStateError::UnknownScriptField {
                script: script.to_string(),
                field: root.clone(),
            }
        })?;
        resolve_leaf_type(&root.ty, &segments[1..])
            .cloned()
            .ok_or_else(|| {
                invalid_script_field(
                    script,
                    field,
                    "",
                    "field path does not match the script's shape",
                )
            })
    }

    pub(crate) fn set_node_script_field_with(
        &mut self,
        node_id: &str,
        script: &str,
        field: &str,
        build: impl FnOnce(&FieldType) -> Result<acacia_binary::Value, EditorStateError>,
    ) -> Result<(), EditorStateError> {
        let node = self.script_edit_node(node_id)?;
        if !node
            .scripts
            .get(script)
            .is_some_and(acacia_binary::Value::is_table)
        {
            return Err(EditorStateError::UnknownScript {
                script: script.to_string(),
            });
        }
        let ty = self.script_field_type(script, field)?;
        let mut segments = parse_field_path(field).expect("the field type resolved its path");
        let behavior = self
            .find_script_behavior(script)
            .expect("the field type resolved its script");
        canonicalize_script_segments(&behavior.descriptor.fields, &mut segments);
        let value = clamp_to_range(&behavior.descriptor.fields, &segments, build(&ty)?);
        self.write_script_field_edit(
            &node,
            script,
            field,
            ScriptFieldEdit { segments, value },
            "",
        )
    }

    fn write_script_field_edit(
        &mut self,
        node: &Node,
        script: &str,
        field: &str,
        edit: ScriptFieldEdit,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let ScriptFieldEdit {
            mut segments,
            value: edit_value,
        } = edit;
        let mut next_node = node.clone();
        {
            let table = next_node
                .scripts
                .get_mut(script)
                .and_then(acacia_binary::Value::as_table_mut)
                .expect("script sub-table existed when the field was read above");
            if let Some(behavior) = self.find_script_behavior(script) {
                canonicalize_script_path(table, &behavior.descriptor.fields, &mut segments);
                if segments.len() > 1 {
                    materialize_script_path(table, &behavior.descriptor.fields, &segments)
                        .map_err(|message| invalid_script_field(script, field, value, message))?;
                }
            }
            set_field_path_value(table, &segments, edit_value)
                .map_err(|message| invalid_script_field(script, field, value, message))?;
        }
        self.commit_script_field_edit(node, next_node, script, field, "Edit")
    }

    pub(super) fn script_edit_node(&mut self, node_id: &str) -> Result<Node, EditorStateError> {
        let nodes = if self.expansion.contains_key(node_id) {
            &self.expanded_nodes
        } else {
            &self.nodes
        };
        if let Some(node) = nodes.iter().find(|node| node.id == node_id) {
            return Ok(node.clone());
        }
        self.console_entries.push(ConsoleEntry::warn(
            format!("Node '{node_id}' no longer exists."),
            "inspector",
        ));
        Err(EditorStateError::InvalidNodeId(node_id.to_string()))
    }

    pub(super) fn commit_script_field_edit(
        &mut self,
        node: &Node,
        mut next_node: Node,
        script: &str,
        field: &str,
        verb: &str,
    ) -> Result<(), EditorStateError> {
        if let (Some(meta), Some(behavior)) = (
            self.expansion.get(&node.id),
            self.find_script_behavior(script),
        ) && let (Some(table), Some(baseline)) = (
            next_node
                .scripts
                .get_mut(script)
                .and_then(acacia_binary::Value::as_table_mut),
            meta.source_baseline_scripts
                .get(script)
                .and_then(acacia_binary::Value::as_table),
        ) {
            normalize_script_table(table, baseline, &behavior.descriptor.fields);
        }
        if node.scripts == next_node.scripts && node.refs == next_node.refs {
            return Ok(());
        }
        next_node.refresh_inspector_fields();
        let label_name = node.label_for_status();
        let mut after = self.current_world_state();
        if self.expansion.contains_key(&node.id) {
            let (root, overrides) = Self::instance_overrides_holding(
                &self.nodes,
                &self.expansion,
                &node.id,
                node,
                &next_node,
                script,
            )?;
            after.nodes[root].overrides = overrides;
            after.nodes[root].refresh_inspector_fields();
        } else {
            let index = self
                .nodes
                .iter()
                .position(|candidate| candidate.id == node.id)
                .ok_or_else(|| EditorStateError::InvalidNodeId(node.id.clone()))?;
            after.nodes[index] = next_node;
        }
        let status_verb = match verb {
            "Edit" => "Edited",
            "Revert" => "Reverted",
            other => other,
        };
        after.viewport_status = format!("{status_verb} {label_name} {script}.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("{verb} {label_name} {script}.{field}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    /// Parse one edit of `field` (a field path) in a script's stored `table`,
    /// typed from the script's descriptor, or from the stored value when the
    /// script is not in the manifest.
    pub(super) fn parse_script_field_edit(
        &self,
        table: &acacia_binary::Table,
        script: &str,
        field: &str,
        value: &str,
    ) -> Result<ScriptFieldEdit, EditorStateError> {
        let mut segments = parse_field_path(field)
            .ok_or_else(|| invalid_script_field(script, field, value, "malformed field path"))?;
        let nested = segments.len() > 1;
        let FieldPathSeg::Key(root_field) = segments[0].clone() else {
            return Err(invalid_script_field(
                script,
                field,
                value,
                "field path must start with a field name",
            ));
        };
        let existing = (!nested).then(|| table.get(field).cloned()).flatten();

        let descriptor_root = self.find_script_behavior(script).and_then(|behavior| {
            let fields = &behavior.descriptor.fields;
            let root = find_script_field(fields, &root_field)?;
            Some((fields, &root.ty))
        });
        if let Some((fields, _)) = descriptor_root {
            canonicalize_script_segments(fields, &mut segments);
        }
        let parsed = match descriptor_root {
            Some((fields, root_ty)) => {
                let leaf_ty = resolve_leaf_type(root_ty, &segments[1..]).ok_or_else(|| {
                    invalid_script_field(
                        script,
                        field,
                        value,
                        "field path does not match the script's shape",
                    )
                })?;
                let parsed = parse_component_field_value(leaf_ty, value, script, field)?;
                clamp_to_range(fields, &segments, parsed)
            }
            None => {
                if nested {
                    return Err(invalid_script_field(
                        script,
                        field,
                        value,
                        "nested field editing needs the script in the manifest",
                    ));
                }
                let existing =
                    existing
                        .as_ref()
                        .ok_or_else(|| EditorStateError::UnknownScriptField {
                            script: script.to_string(),
                            field: field.to_string(),
                        })?;
                parse_script_field_value(existing, value, script, field)?
            }
        };
        Ok(ScriptFieldEdit {
            segments,
            value: parsed,
        })
    }

    /// Insert / remove / reorder an element of an array field inside the selected
    /// node's attached script. `path` addresses the array (e.g. `waypoints`).
    /// Inserts append a default-valued element typed from the array's element
    /// type, resolved from the script's behaviour descriptor. The script mirror
    /// of [`Self::mutate_selected_node_component_array`].
    pub fn mutate_selected_node_script_array(
        &mut self,
        script: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing scripts.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.mutate_node_script_array(&node_id, script, path, op)
    }

    /// Insert / remove / reorder an element of an array field inside the named
    /// node's attached script, without changing the selection. The script mirror
    /// of [`Self::mutate_node_component_array`]: the element type comes from the
    /// behaviour DESCRIPTOR manifest field (not a component registry), and an
    /// array field that was seeded default-less (so absent from the table) is
    /// materialized as an empty array before the first insert.
    pub fn mutate_node_script_array(
        &mut self,
        node_id: &str,
        script: &str,
        path: &str,
        op: ComponentArrayOp,
    ) -> Result<(), EditorStateError> {
        let mut segments = parse_field_path(path)
            .ok_or_else(|| invalid_script_field(script, path, "", "malformed field path"))?;
        let element_ty = {
            let behavior = self.find_script_behavior(script).ok_or_else(|| {
                invalid_script_field(
                    script,
                    path,
                    "",
                    "array editing needs the script in the manifest",
                )
            })?;
            canonicalize_script_segments(&behavior.descriptor.fields, &mut segments);
            let FieldPathSeg::Key(root_field) = &segments[0] else {
                return Err(invalid_script_field(
                    script,
                    path,
                    "",
                    "field path must start with a field name",
                ));
            };
            let root_ty = &find_script_field(&behavior.descriptor.fields, root_field)
                .ok_or_else(|| EditorStateError::UnknownScriptField {
                    script: script.to_string(),
                    field: root_field.clone(),
                })?
                .ty;
            match resolve_leaf_type(root_ty, &segments[1..]) {
                Some(FieldType::Array { element }) => (**element).clone(),
                _ => {
                    return Err(invalid_script_field(
                        script,
                        path,
                        "",
                        "field path does not point to an array",
                    ));
                }
            }
        };

        if element_ty.contains_reference() {
            return self.mutate_node_script_reference_collection(
                node_id,
                script,
                path,
                &element_ty,
                op,
            );
        }

        let node = self.script_edit_node(node_id)?;
        if node
            .scripts
            .get(script)
            .and_then(acacia_binary::Value::as_table)
            .is_none()
        {
            return Err(EditorStateError::UnknownScript {
                script: script.to_string(),
            });
        }

        let mut next_node = node.clone();
        {
            let table = next_node
                .scripts
                .get_mut(script)
                .and_then(acacia_binary::Value::as_table_mut)
                .expect("script sub-table existed when checked above");
            let behavior = self
                .find_script_behavior(script)
                .expect("the array type resolved its script");
            canonicalize_script_path(table, &behavior.descriptor.fields, &mut segments);
            materialize_script_path(table, &behavior.descriptor.fields, &segments)
                .map_err(|message| invalid_script_field(script, path, "", message))?;
            let array = array_at_path(table, &segments)
                .map_err(|message| invalid_script_field(script, path, "", message))?;
            match op {
                ComponentArrayOp::Insert => array.push(default_value_for_type(&element_ty)),
                ComponentArrayOp::Remove(i) => {
                    if i >= array.len() {
                        return Err(invalid_script_field(
                            script,
                            path,
                            "",
                            "array index out of bounds",
                        ));
                    }
                    array.remove(i);
                }
                ComponentArrayOp::Move { from, to } => {
                    if from >= array.len() || to >= array.len() {
                        return Err(invalid_script_field(
                            script,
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
        self.commit_script_field_edit(&node, next_node, script, path, "Edit")
    }
}
