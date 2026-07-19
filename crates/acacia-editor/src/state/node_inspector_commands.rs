use super::command_state::EditorCommand;
use super::console::ConsoleEntry;
use super::node_validation::{
    validate_node_name, validate_node_transform, validate_node_transform_2d,
};
use super::value_format::{parse_euler_degrees_to_quat, parse_f32_scalar, parse_vec2, parse_vec3};
use super::{EditorState, EditorStateError, NodeDimension};

impl EditorState {
    pub fn flush_selected_node_inspector(
        &mut self,
        name: &str,
        position: &str,
        rotation: &str,
        scale: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            return Ok(());
        }

        let Some(index) = self
            .nodes
            .iter()
            .position(|node| node.id == self.selected_node_id)
        else {
            return Err(EditorStateError::NoSelectedNode);
        };

        let name = name.trim();
        validate_node_name(&self.selected_node_id, name)?;
        let mut next_node = self.nodes[index].clone();
        next_node.name = name.to_string();
        next_node.position = parse_vec3(position)?;
        next_node.rotation = parse_euler_degrees_to_quat(rotation)?;
        next_node.scale = parse_vec3(scale)?;
        validate_node_transform(&next_node)?;

        if next_node.name == self.nodes[index].name
            && next_node.position == self.nodes[index].position
            && next_node.rotation == self.nodes[index].rotation
            && next_node.scale == self.nodes[index].scale
        {
            return Ok(());
        }

        next_node.refresh_inspector_fields();
        let mut after = self.current_world_state();
        let label_name = self.nodes[index].label_for_status();
        after.nodes[index] = next_node;
        after.viewport_status = format!("Edited {label_name} inspector.");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {label_name} inspector"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_selected_node_transform_field(
        &mut self,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before editing transform.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        };
        let node_id = self.selected_node_id.clone();
        self.set_node_transform_field(&node_id, field, value)
    }

    pub fn set_node_transform_field(
        &mut self,
        node_id: &str,
        field: &str,
        value: &str,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            if let Some(meta) = self.expansion.get(node_id).cloned() {
                let Some(node) = self
                    .expanded_nodes
                    .iter()
                    .find(|node| node.id == node_id)
                    .cloned()
                else {
                    return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
                };
                if node.dimension == NodeDimension::General {
                    return Err(EditorStateError::InvalidTransformInput {
                        value: value.to_string(),
                        message: format!("a general node has no transform field '{field}'"),
                    });
                }

                let mut next_node = node.clone();
                if next_node.dimension == NodeDimension::D2 {
                    let mut transform_2d = next_node.transform_2d.clone().unwrap_or_default();
                    match field {
                        "position" => transform_2d.position = parse_vec2(value)?,
                        "rotation" => transform_2d.rotation = parse_f32_scalar(value)?,
                        "scale" => transform_2d.scale = parse_vec2(value)?,
                        _ => {
                            return Err(EditorStateError::InvalidTransformInput {
                                value: value.to_string(),
                                message: format!("unknown transform field '{field}'"),
                            });
                        }
                    }
                    validate_node_transform_2d(&next_node.id, &transform_2d)?;
                    next_node.transform_2d = Some(transform_2d);
                } else {
                    match field {
                        "position" => {
                            next_node.position = parse_vec3(value)?;
                        }
                        "rotation" => {
                            next_node.rotation = parse_euler_degrees_to_quat(value)?;
                        }
                        "scale" => {
                            next_node.scale = parse_vec3(value)?;
                        }
                        _ => {
                            return Err(EditorStateError::InvalidTransformInput {
                                value: value.to_string(),
                                message: format!("unknown transform field '{field}'"),
                            });
                        }
                    }
                    validate_node_transform(&next_node)?;
                }
                if next_node.position == node.position
                    && next_node.rotation == node.rotation
                    && next_node.scale == node.scale
                    && next_node.transform_2d == node.transform_2d
                {
                    return Ok(());
                }
                next_node.refresh_inspector_fields();
                return self.apply_instance_transform_override(&meta, &next_node, "Edited");
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        if self.nodes[index].dimension == NodeDimension::General {
            return Err(EditorStateError::InvalidTransformInput {
                value: value.to_string(),
                message: format!("a general node has no transform field '{field}'"),
            });
        }

        let mut next_node = self.nodes[index].clone();
        if next_node.dimension == NodeDimension::D2 {
            let mut transform_2d = next_node.transform_2d.clone().unwrap_or_default();
            match field {
                "position" => transform_2d.position = parse_vec2(value)?,
                "rotation" => transform_2d.rotation = parse_f32_scalar(value)?,
                "scale" => transform_2d.scale = parse_vec2(value)?,
                _ => {
                    return Err(EditorStateError::InvalidTransformInput {
                        value: value.to_string(),
                        message: format!("unknown transform field '{field}'"),
                    });
                }
            }
            validate_node_transform_2d(&next_node.id, &transform_2d)?;
            next_node.transform_2d = Some(transform_2d);
        } else {
            match field {
                "position" => {
                    next_node.position = parse_vec3(value)?;
                }
                "rotation" => {
                    next_node.rotation = parse_euler_degrees_to_quat(value)?;
                }
                "scale" => {
                    next_node.scale = parse_vec3(value)?;
                }
                _ => {
                    return Err(EditorStateError::InvalidTransformInput {
                        value: value.to_string(),
                        message: format!("unknown transform field '{field}'"),
                    });
                }
            }
            validate_node_transform(&next_node)?;
        }

        if next_node.position == self.nodes[index].position
            && next_node.rotation == self.nodes[index].rotation
            && next_node.scale == self.nodes[index].scale
            && next_node.transform_2d == self.nodes[index].transform_2d
        {
            return Ok(());
        }

        next_node.refresh_inspector_fields();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.viewport_status =
            format!("Edited {} transform.", self.nodes[index].label_for_status());

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Edit {} transform", self.nodes[index].label_for_status()),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
