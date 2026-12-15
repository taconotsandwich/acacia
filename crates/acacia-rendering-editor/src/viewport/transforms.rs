use acacia_core::Entity;
use acacia_ecs::{Transform2D, Transform3D, World};
use acacia_node::{NodeData, TransformData2D, TransformData3D};
use glam::{Quat, Vec2, Vec3};

use super::RuntimeSnapshotIssue;

pub(super) fn apply_live_node_transform(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
) -> Result<bool, RuntimeSnapshotIssue> {
    let mut changed = false;
    if let Some(transform) = &node.transform_3d {
        let live = local_transform_3d_from_data(node, transform)?;
        let Some(target) = world.get_component_mut::<Transform3D>(entity) else {
            return Err(RuntimeSnapshotIssue::MissingTransform3D {
                id: node.id,
                name: node.name.to_string(),
            });
        };
        if target.position != live.position || target.rotation != live.rotation || target.scale != live.scale {
            *target = live;
            changed = true;
        }
    }

    if let Some(transform) = &node.transform_2d {
        let live = transform_2d_from_data(node, transform)?;
        let Some(target) = world.get_component_mut::<Transform2D>(entity) else {
            return Err(RuntimeSnapshotIssue::MissingTransform2D {
                id: node.id,
                name: node.name.to_string(),
            });
        };
        if target.position != live.position || target.rotation != live.rotation || target.scale != live.scale {
            *target = live;
            changed = true;
        }
    }

    Ok(changed)
}

fn local_transform_3d_from_data(
    node: &NodeData,
    transform: &TransformData3D,
) -> Result<Transform3D, RuntimeSnapshotIssue> {
    validate_finite(node, "position", &transform.position)?;
    validate_finite(node, "rotation", &transform.rotation)?;
    validate_finite(node, "scale", &transform.scale)?;
    let rotation = Quat::from_xyzw(
        transform.rotation[0],
        transform.rotation[1],
        transform.rotation[2],
        transform.rotation[3],
    );
    let length_squared = rotation.length_squared();
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return Err(RuntimeSnapshotIssue::NonNormalizableRotation3D {
            id: node.id,
            name: node.name.to_string(),
        });
    }
    Ok(Transform3D {
        position: Vec3::new(transform.position[0], transform.position[1], transform.position[2]),
        rotation: rotation.normalize(),
        scale: Vec3::new(transform.scale[0], transform.scale[1], transform.scale[2]),
    })
}

fn transform_2d_from_data(node: &NodeData, transform: &TransformData2D) -> Result<Transform2D, RuntimeSnapshotIssue> {
    validate_finite(node, "position", &transform.position)?;
    validate_finite(node, "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(RuntimeSnapshotIssue::NonFiniteRotation2D {
            id: node.id,
            name: node.name.to_string(),
        });
    }
    Ok(Transform2D {
        position: Vec2::new(transform.position[0], transform.position[1]),
        rotation: transform.rotation,
        scale: Vec2::new(transform.scale[0], transform.scale[1]),
    })
}

fn validate_finite<const N: usize>(
    node: &NodeData,
    field: &'static str,
    values: &[f32; N],
) -> Result<(), RuntimeSnapshotIssue> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(RuntimeSnapshotIssue::NonFiniteTransformField {
                id: node.id,
                name: node.name.to_string(),
                field,
                index,
            });
        }
    }
    Ok(())
}
