use acacia_node::Transform2DData;

use super::command_state::{EditorCommand, SelectionState, WorldState};
use super::console::ConsoleEntry;
use super::node_instance_overrides::{
    prune_overrides, remove_override_transform, set_override_transform,
    transform_2d_override_table, transform_3d_override_table,
};
use super::node_instances::ExpansionMeta;
use super::node_validation::{
    transform_2d_from_transform_3d, validate_node_transform, validate_node_transform_2d,
};
use super::{EditorState, EditorStateError, Node, NodeDimension};

impl EditorState {
    pub fn set_node_transform(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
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
                let next_node = self.transformed_node(&node, position, rotation, scale)?;
                return self.apply_instance_transform_override(&meta, &next_node, "Edited");
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let next_node = self.transformed_node_at(index, position, rotation, scale)?;

        if next_node.position == self.nodes[index].position
            && next_node.rotation == self.nodes[index].rotation
            && next_node.scale == self.nodes[index].scale
            && next_node.transform_2d == self.nodes[index].transform_2d
        {
            return Ok(());
        }

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Edited {label_name} transform.");

        self.execute_command(EditorCommand::World {
            label: format!("Edit {label_name} transform"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_transform_2d(
        &mut self,
        node_id: &str,
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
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
                let next_node = self.transformed_node_2d(&node, position, rotation, scale)?;
                return self.apply_instance_transform_override(&meta, &next_node, "Edited");
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let next_node = self.transformed_node_2d(&self.nodes[index], position, rotation, scale)?;
        if next_node.transform_2d == self.nodes[index].transform_2d {
            return Ok(());
        }

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Edited {label_name} transform.");

        self.execute_command(EditorCommand::World {
            label: format!("Edit {label_name} transform"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_transform_3d(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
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
                let next_node = self.transformed_node_3d(&node, position, rotation, scale)?;
                return self.apply_instance_transform_override(&meta, &next_node, "Edited");
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let next_node = self.transformed_node_3d(&self.nodes[index], position, rotation, scale)?;

        if next_node.position == self.nodes[index].position
            && next_node.rotation == self.nodes[index].rotation
            && next_node.scale == self.nodes[index].scale
        {
            return Ok(());
        }

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Edited {label_name} transform.");

        self.execute_command(EditorCommand::World {
            label: format!("Edit {label_name} transform"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_transform_preview(
        &mut self,
        node_id: &str,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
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
                let next_node = self.transformed_node(&node, position, rotation, scale)?;
                let label_name = next_node.label_for_status();
                let after = self.world_state_with_instance_transform_override(
                    &self.current_world_state(),
                    &meta,
                    &next_node,
                    format!("Editing {label_name} transform."),
                )?;
                self.apply_world_state(&after);
                return Ok(());
            }
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let next_node = self.transformed_node_at(index, position, rotation, scale)?;
        if next_node.position == self.nodes[index].position
            && next_node.rotation == self.nodes[index].rotation
            && next_node.scale == self.nodes[index].scale
            && next_node.transform_2d == self.nodes[index].transform_2d
        {
            return Ok(());
        }

        let label_name = self.nodes[index].label_for_status();
        self.nodes[index] = next_node;
        self.rebuild_expanded();
        self.viewport_status = format!("Editing {label_name} transform.");
        Ok(())
    }

    pub fn commit_node_transform(
        &mut self,
        node_id: &str,
        start_position: [f32; 3],
        start_rotation: [f32; 4],
        start_scale: [f32; 3],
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
                let start_node =
                    self.transformed_node(&node, start_position, start_rotation, start_scale)?;
                let before = self.world_state_with_instance_transform_override(
                    &self.current_world_state(),
                    &meta,
                    &start_node,
                    self.viewport_status.clone(),
                )?;
                if before.nodes == self.nodes {
                    return Ok(());
                }
                let label_name = node.label_for_status();
                let mut after = self.current_world_state();
                after.selection = SelectionState::node(node_id.to_string());
                after.viewport_status = format!("Edited {label_name} transform.");
                self.execute_command(EditorCommand::World {
                    label: format!("Edit {label_name} transform"),
                    before,
                    after,
                });
                return Ok(());
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        let start_node =
            self.transformed_node_at(index, start_position, start_rotation, start_scale)?;
        if start_node.position == self.nodes[index].position
            && start_node.rotation == self.nodes[index].rotation
            && start_node.scale == self.nodes[index].scale
            && start_node.transform_2d == self.nodes[index].transform_2d
        {
            return Ok(());
        }

        let label_name = self.nodes[index].label_for_status();
        let mut before = self.current_world_state();
        before.nodes[index] = start_node;
        before.selection = SelectionState::node(node_id.to_string());
        before.viewport_status = format!("Selected node: {label_name}");
        let mut after = self.current_world_state();
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Edited {label_name} transform.");

        self.execute_command(EditorCommand::World {
            label: format!("Edit {label_name} transform"),
            before,
            after,
        });
        Ok(())
    }

    fn transformed_node_at(
        &self,
        index: usize,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Result<Node, EditorStateError> {
        self.transformed_node(&self.nodes[index], position, rotation, scale)
    }

    fn transformed_node(
        &self,
        node: &Node,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Result<Node, EditorStateError> {
        // A general node carries no transform of any kind, so there is nothing to
        // set. Reject with the campaign's established phrasing rather than writing
        // dead 3D fields that `to_node_data` would silently drop on save. This is
        // the one set entry point, so every caller (host route, viewport gizmo
        // drag) gets the same dimension-correct behavior.
        if node.dimension == NodeDimension::General {
            return Err(EditorStateError::GeneralNodeTransform);
        }

        let mut next_node = node.clone();
        // A 2D node's real values live in `transform_2d`; map the 3D-shaped input
        // onto it using the SAME projection the dimensioned create path uses
        // (drop z position, take the Z-axis angle of the quaternion, drop z scale).
        // Non-planar input is projected, not rejected — matching create exactly.
        if next_node.dimension == NodeDimension::D2 {
            let transform_2d = transform_2d_from_transform_3d(position, rotation, scale);
            validate_node_transform_2d(&next_node.id, &transform_2d)?;
            next_node.transform_2d = Some(transform_2d);
        } else {
            next_node.position = position;
            next_node.rotation = rotation;
            next_node.scale = scale;
            validate_node_transform(&next_node)?;
        }
        next_node.refresh_inspector_fields();
        Ok(next_node)
    }

    fn transformed_node_2d(
        &self,
        node: &Node,
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
    ) -> Result<Node, EditorStateError> {
        match node.dimension {
            NodeDimension::General => return Err(EditorStateError::GeneralNodeTransform),
            NodeDimension::D3 => {
                return Err(EditorStateError::InvalidTransform {
                    node_id: node.id.clone(),
                    message: "3D nodes must be edited through SetTransform3D".to_string(),
                });
            }
            NodeDimension::D2 => {}
        }

        let transform_2d = Transform2DData {
            position,
            rotation,
            scale,
        };
        validate_node_transform_2d(&node.id, &transform_2d)?;
        let mut next_node = node.clone();
        next_node.transform_2d = Some(transform_2d);
        next_node.refresh_inspector_fields();
        Ok(next_node)
    }

    fn transformed_node_3d(
        &self,
        node: &Node,
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    ) -> Result<Node, EditorStateError> {
        match node.dimension {
            NodeDimension::General => return Err(EditorStateError::GeneralNodeTransform),
            NodeDimension::D2 => {
                return Err(EditorStateError::InvalidTransform {
                    node_id: node.id.clone(),
                    message: "2D nodes must be edited through SetTransform2D".to_string(),
                });
            }
            NodeDimension::D3 => {}
        }

        let mut next_node = node.clone();
        next_node.position = position;
        next_node.rotation = rotation;
        next_node.scale = scale;
        validate_node_transform(&next_node)?;
        next_node.refresh_inspector_fields();
        Ok(next_node)
    }

    fn transform_override_delta_for(
        &self,
        meta: &ExpansionMeta,
        node: &Node,
    ) -> Result<(String, Option<toml::Table>), EditorStateError> {
        match node.dimension {
            NodeDimension::General => Err(EditorStateError::GeneralNodeTransform),
            NodeDimension::D3 => {
                let matches_baseline = meta.source_baseline_dimension == NodeDimension::D3
                    && node.position == meta.source_baseline_position
                    && node.rotation == meta.source_baseline_rotation
                    && node.scale == meta.source_baseline_scale;
                let delta = (!matches_baseline)
                    .then(|| transform_3d_override_table(node.position, node.rotation, node.scale));
                Ok(("transform_3d".to_string(), delta))
            }
            NodeDimension::D2 => {
                let transform_2d = node.transform_2d.clone().unwrap_or_default();
                let matches_baseline = meta.source_baseline_dimension == NodeDimension::D2
                    && meta.source_baseline_transform_2d.as_ref() == Some(&transform_2d);
                let delta = (!matches_baseline).then(|| transform_2d_override_table(&transform_2d));
                Ok(("transform_2d".to_string(), delta))
            }
        }
    }

    fn world_state_with_instance_transform_override(
        &self,
        base: &WorldState,
        meta: &ExpansionMeta,
        node: &Node,
        viewport_status: String,
    ) -> Result<WorldState, EditorStateError> {
        let Some(index) = base
            .nodes
            .iter()
            .position(|candidate| candidate.id == meta.instance_root_id)
        else {
            return Err(EditorStateError::NoSelectedNode);
        };
        let (transform_key, delta) = self.transform_override_delta_for(meta, node)?;
        let mut overrides = base.nodes[index].overrides.clone().unwrap_or_default();
        remove_override_transform(&mut overrides, &meta.source_node_id, "transform_2d");
        remove_override_transform(&mut overrides, &meta.source_node_id, "transform_3d");
        if let Some(delta) = delta {
            set_override_transform(&mut overrides, &meta.source_node_id, &transform_key, delta);
        }
        prune_overrides(&mut overrides);
        let next_overrides = if overrides.is_empty() {
            None
        } else {
            Some(overrides)
        };

        let mut next_root = base.nodes[index].clone();
        next_root.overrides = next_overrides;
        next_root.refresh_inspector_fields();

        let mut next = base.clone();
        next.nodes[index] = next_root;
        next.selection = SelectionState::node(node.id.clone());
        next.viewport_status = viewport_status;
        Ok(next)
    }

    pub(super) fn apply_instance_transform_override(
        &mut self,
        meta: &ExpansionMeta,
        node: &Node,
        verb: &str,
    ) -> Result<(), EditorStateError> {
        let label_name = node.label_for_status();
        let before = self.current_world_state();
        let after = self.world_state_with_instance_transform_override(
            &before,
            meta,
            node,
            format!("{verb} {label_name} transform."),
        )?;
        if after.nodes == before.nodes {
            return Ok(());
        }
        self.execute_command(EditorCommand::World {
            label: format!("{verb} {label_name} transform"),
            before,
            after,
        });
        Ok(())
    }
}
