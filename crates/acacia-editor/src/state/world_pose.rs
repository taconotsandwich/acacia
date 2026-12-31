//! The local transform that keeps a node where it is in the world once it
//! hangs under another parent, with the transform math of the package that
//! owns each dimension's transforms. A node composes with the unbroken run
//! of ancestors of its own dimension, as the editor reports world
//! transforms.

use std::collections::HashSet;
use std::sync::Arc;

use acacia_node::{NodeDimension, TransformData2D, TransformData3D};
use glam::{Affine2, Mat4, Quat, Vec2, Vec3};

use super::{EditorState, EditorStateError, Node};

impl EditorState {
    /// Convert a world-space 3D position into local space under `parent_id`,
    /// reusing the linked 3D transform provider when registered and falling
    /// back to affine inversion over the parent chain otherwise.
    pub(super) fn localized_world_position_3d(&self, parent_id: Option<&str>, world_position: [f32; 3]) -> [f32; 3] {
        let parent = chain(&self.nodes, parent_id, NodeDimension::D3, transform_3d);
        if parent.is_empty() {
            return world_position;
        }
        let local = if let Some(provider) = crate::package::world_transform_3d() {
            let world = TransformData3D {
                position: world_position,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            };
            (provider.localize)(&parent, &world).position
        } else {
            let parent_world = parent.iter().fold(Mat4::IDENTITY, |acc, item| {
                acc * Mat4::from_scale_rotation_translation(
                    Vec3::from_array(item.scale),
                    Quat::from_array(item.rotation).normalize(),
                    Vec3::from_array(item.position),
                )
            });
            parent_world
                .inverse()
                .transform_point3(Vec3::from_array(world_position))
                .to_array()
        };
        if local.iter().all(|value| value.is_finite()) {
            local
        } else {
            [0.0, 0.0, 0.0]
        }
    }

    /// Convert a world-space 2D position into local space under `parent_id`,
    /// reusing the linked 2D transform provider when registered and falling
    /// back to 2D affine inversion over the parent chain otherwise.
    pub(super) fn localized_world_position_2d(&self, parent_id: Option<&str>, world_position: [f32; 2]) -> [f32; 2] {
        let parent = chain(&self.nodes, parent_id, NodeDimension::D2, transform_2d);
        if parent.is_empty() {
            return world_position;
        }
        let local = if let Some(provider) = crate::package::world_transform_2d() {
            let world = TransformData2D {
                position: world_position,
                rotation: 0.0,
                scale: [1.0, 1.0],
            };
            (provider.localize)(&parent, &world).position
        } else {
            let parent_world = parent.iter().fold(Affine2::IDENTITY, |acc, item| {
                acc * Affine2::from_scale_angle_translation(
                    Vec2::from_array(item.scale),
                    item.rotation,
                    Vec2::from_array(item.position),
                )
            });
            parent_world
                .inverse()
                .transform_point2(Vec2::from_array(world_position))
                .to_array()
        };
        if local.iter().all(|value| value.is_finite()) {
            local
        } else {
            [0.0, 0.0]
        }
    }

    /// Give `node_id`, as `self` holds it, the local transform in `nodes`
    /// that keeps its world transform under `new_parent`, a parent `nodes`
    /// holds. A general node has no transform and keeps none.
    pub(super) fn keep_world_transform(
        &self,
        nodes: &mut [Arc<Node>],
        node_id: &str,
        new_parent: Option<&str>,
    ) -> Result<(), EditorStateError> {
        let Some(node) = self.nodes.iter().find(|node| node.id == node_id) else {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        let missing = |package: &str| EditorStateError::InvalidTransform {
            node_id: node_id.to_string(),
            message: format!("keeping its world transform requires {package}"),
        };
        match node.dimension() {
            NodeDimension::General => Ok(()),
            NodeDimension::D3 => {
                let provider = crate::package::world_transform_3d().ok_or_else(|| missing("acacia-rendering3d"))?;
                let world = (provider.compose)(&chain(&self.nodes, Some(node_id), NodeDimension::D3, transform_3d));
                let parent = chain(nodes, new_parent, NodeDimension::D3, transform_3d);
                let local = (provider.localize)(&parent, &world);
                if let Some(target) = nodes.iter_mut().find(|node| node.id == node_id).map(Arc::make_mut) {
                    target.position = local.position;
                    target.rotation = local.rotation;
                    target.scale = local.scale;
                    target.refresh_inspector_fields();
                }
                Ok(())
            }
            NodeDimension::D2 => {
                let provider = crate::package::world_transform_2d().ok_or_else(|| missing("acacia-rendering2d"))?;
                let world = (provider.compose)(&chain(&self.nodes, Some(node_id), NodeDimension::D2, transform_2d));
                let parent = chain(nodes, new_parent, NodeDimension::D2, transform_2d);
                let local = (provider.localize)(&parent, &world);
                if let Some(target) = nodes.iter_mut().find(|node| node.id == node_id).map(Arc::make_mut) {
                    target.transform_2d = Some(local);
                    target.refresh_inspector_fields();
                }
                Ok(())
            }
        }
    }
}

fn transform_3d(node: &Node) -> TransformData3D {
    TransformData3D {
        position: node.position,
        rotation: node.rotation,
        scale: node.scale,
    }
}

fn transform_2d(node: &Node) -> TransformData2D {
    node.transform_2d.clone().unwrap_or_default()
}

/// The local transforms of `start` and its unbroken run of `dimension`
/// ancestors, root first; empty when `start` is no node of `dimension`. A
/// node of `dimension` under `start` composes with this chain.
fn chain<T>(nodes: &[Arc<Node>], start: Option<&str>, dimension: NodeDimension, local: fn(&Node) -> T) -> Vec<T> {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut next = start;
    while let Some(id) = next {
        let Some(node) = nodes.iter().find(|node| node.id == id) else {
            break;
        };
        if node.dimension() != dimension || !visited.insert(id) {
            break;
        }
        chain.push(local(node));
        next = node.parent_id.as_deref();
    }
    chain.reverse();
    chain
}
