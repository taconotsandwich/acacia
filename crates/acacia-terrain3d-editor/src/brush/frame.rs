//! Node lookup and world-to-terrain-local coordinate frame conversion.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use glam::{Mat4, Quat, Vec2, Vec3};

use super::BrushError;

/// World-to-terrain-local transform resolved once from the node's parent chain
/// and `Terrain3D`'s `WorldOriginXZ`.
pub(super) struct TerrainBrushFrame {
    pub(super) center_local_xz: Vec2,
    col_x: Vec3,
    col_z: Vec3,
    pub(super) max_local_dx: f32,
    pub(super) max_local_dz: f32,
    inv_world: Mat4,
}

impl TerrainBrushFrame {
    pub(super) fn resolve(
        nodes: &[Arc<Node>],
        node_id: &str,
        world_origin_xz: Vec2,
        world_position: Vec3,
        world_radius: f32,
    ) -> Result<Self, BrushError> {
        let world_matrix = compose_node_world_matrix(nodes, node_id)?;
        let det = world_matrix.determinant();
        if !det.is_finite() || det.abs() <= 1e-12 {
            return Err(BrushError::State(format!(
                "Terrain3D node '{node_id}' has a singular world transform."
            )));
        }
        let inv_world = world_matrix.inverse();
        if !mat4_is_finite(inv_world) {
            return Err(BrushError::State(format!(
                "Terrain3D node '{node_id}' has a non-invertible world transform."
            )));
        }
        let vertical_scale = inv_world.transform_vector3(Vec3::Y).y;
        if !vertical_scale.is_finite() || vertical_scale.abs() <= 1e-6 {
            return Err(BrushError::State(format!(
                "Terrain3D node '{node_id}' has a degenerate vertical world transform."
            )));
        }
        let p_node = inv_world.transform_point3(world_position);
        if !p_node.is_finite() {
            return Err(BrushError::State(format!(
                "World position maps to a non-finite local position on Terrain3D node '{node_id}'."
            )));
        }
        let center_local_xz = Vec2::new(p_node.x - world_origin_xz.x, p_node.z - world_origin_xz.y);
        let col_x = world_matrix.x_axis.truncate();
        let col_z = world_matrix.z_axis.truncate();
        let r0 = Vec3::new(inv_world.x_axis.x, inv_world.y_axis.x, inv_world.z_axis.x);
        let r2 = Vec3::new(inv_world.x_axis.z, inv_world.y_axis.z, inv_world.z_axis.z);
        let max_local_dx = r0.length() * world_radius;
        let max_local_dz = r2.length() * world_radius;
        if !max_local_dx.is_finite() || !max_local_dz.is_finite() {
            return Err(BrushError::State(format!(
                "Brush radius maps to a non-finite local extent on Terrain3D node '{node_id}'."
            )));
        }
        Ok(Self {
            center_local_xz,
            col_x,
            col_z,
            max_local_dx,
            max_local_dz,
            inv_world,
        })
    }

    pub(super) fn world_distance(&self, local_x: f32, local_z: f32) -> f32 {
        let dx = local_x - self.center_local_xz.x;
        let dz = local_z - self.center_local_xz.y;
        (self.col_x * dx + self.col_z * dz).length()
    }

    pub(super) fn local_height(&self, world_position: Vec3, world_height: f32) -> Result<f32, BrushError> {
        let local_y = self
            .inv_world
            .transform_point3(Vec3::new(world_position.x, world_height, world_position.z))
            .y;
        if !local_y.is_finite() {
            return Err(BrushError::InvalidArguments(
                "target height maps to a non-finite terrain-local height".into(),
            ));
        }
        Ok(local_y)
    }

    pub(super) fn local_delta(&self, world_delta: f32) -> Result<f32, BrushError> {
        let local_dy = self.inv_world.transform_vector3(Vec3::new(0.0, world_delta, 0.0)).y;
        if !local_dy.is_finite() {
            return Err(BrushError::InvalidArguments(
                "height delta maps to a non-finite terrain-local delta".into(),
            ));
        }
        Ok(local_dy)
    }
}

pub(super) fn read_terrain_component(state: &EditorState, node_id: &str) -> Result<(String, Vec2), BrushError> {
    read_terrain_component_from_nodes(state.world_document_path(), state.expanded_nodes(), node_id)
}

pub(super) fn read_terrain_component_from_nodes(
    world_document_path: Option<&str>,
    nodes: &[Arc<Node>],
    node_id: &str,
) -> Result<(String, Vec2), BrushError> {
    if world_document_path.is_none() && nodes.is_empty() {
        return Err(BrushError::State("No world document is loaded.".into()));
    }
    let Some(node) = nodes.iter().find(|node| node.id == node_id) else {
        return Err(BrushError::State(format!("Node '{node_id}' was not found.")));
    };
    if node.dimension() != NodeDimension::D3 {
        return Err(BrushError::State(format!("Node '{node_id}' is not a 3D node.")));
    }
    let Some(table) = node
        .components
        .get("Terrain3D")
        .or_else(|| node.components.get("acacia.terrain.Terrain3D"))
        .and_then(Value::as_table)
    else {
        return Err(BrushError::State(format!(
            "Node '{node_id}' has no Terrain3D component."
        )));
    };
    let terrain_data_ref = table
        .get("TerrainData")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BrushError::State(format!(
                "Terrain3D component on node '{node_id}' has no TerrainData asset reference."
            ))
        })?;
    if terrain_data_ref.parse::<AssetId>().is_ok_and(|id| id == AssetId::NIL) {
        return Err(BrushError::State(format!(
            "Terrain3D component on node '{node_id}' references the nil TerrainData asset id."
        )));
    }
    let origin_x = optional_table_f32(table, "WorldOriginX", node_id)?;
    let origin_z = optional_table_f32(table, "WorldOriginZ", node_id)?;
    Ok((terrain_data_ref.to_owned(), Vec2::new(origin_x, origin_z)))
}

fn optional_table_f32(table: &Table, key: &str, node_id: &str) -> Result<f32, BrushError> {
    let Some(value) = table.get(key) else {
        return Ok(0.0);
    };
    let number = match value {
        Value::Float(v) => *v as f32,
        Value::Integer(v) => *v as f32,
        _ => {
            return Err(BrushError::State(format!(
                "Terrain3D.{key} on node '{node_id}' must be a number."
            )));
        }
    };
    if !number.is_finite() {
        return Err(BrushError::State(format!(
            "Terrain3D.{key} on node '{node_id}' must be finite."
        )));
    }
    Ok(number)
}

pub(super) fn compose_node_world_matrix(nodes: &[Arc<Node>], node_id: &str) -> Result<Mat4, BrushError> {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut current = Some(node_id);
    while let Some(id) = current {
        if !visited.insert(id) {
            return Err(BrushError::State(format!(
                "The node hierarchy containing Terrain3D node '{node_id}' has a cycle."
            )));
        }
        let Some(node) = nodes.iter().find(|node| node.id == id) else {
            break;
        };
        if node.dimension() != NodeDimension::D3 {
            break;
        }
        chain.push(node);
        current = node.parent_id.as_deref();
    }
    chain.reverse();

    let mut world = Mat4::IDENTITY;
    for node in chain {
        let pos = Vec3::from_array(node.position);
        let rot = Quat::from_array(node.rotation);
        let scale = Vec3::from_array(node.scale);
        if !pos.is_finite() {
            return Err(BrushError::State(format!(
                "Node '{}' has a non-finite position in Terrain3D transform chain.",
                node.id
            )));
        }
        if !rot.is_finite() || rot.length_squared() <= 1e-12 {
            return Err(BrushError::State(format!(
                "Node '{}' has a degenerate or non-finite rotation in Terrain3D transform chain.",
                node.id
            )));
        }
        if !scale.is_finite() || scale.x.abs() <= 1e-6 || scale.y.abs() <= 1e-6 || scale.z.abs() <= 1e-6 {
            return Err(BrushError::State(format!(
                "Node '{}' has a zero or non-finite scale {:?} in Terrain3D transform chain.",
                node.id, node.scale
            )));
        }
        world *= Mat4::from_scale_rotation_translation(scale, rot.normalize(), pos);
    }
    Ok(world)
}

fn mat4_is_finite(matrix: Mat4) -> bool {
    matrix.x_axis.is_finite() && matrix.y_axis.is_finite() && matrix.z_axis.is_finite() && matrix.w_axis.is_finite()
}
