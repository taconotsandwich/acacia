use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector2, Vector3};
use acacia_ecs::{Transform2D, Transform3D, World};
use acacia_node::{NodeData, TransformData2D, TransformData3D};
use glam::Quat;

use super::RuntimeSnapshotError;

pub(super) fn apply_live_node_transform(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
) -> Result<bool, RuntimeSnapshotError> {
    let mut changed = false;
    if let Some(transform) = &node.transform_3d {
        let live = local_transform_3d_from_data(node, transform)?;
        let Some(mut target) = world.get_component_mut::<Transform3D>(entity) else {
            return Err(RuntimeSnapshotError::MissingTransform3D {
                id: node.id,
                name: node.name.to_string(),
            });
        };
        if target.local_position() != live.local_position()
            || target.local_rotation() != live.local_rotation()
            || target.local_scale() != live.local_scale()
        {
            *target = live;
            changed = true;
        }
    }

    if let Some(transform) = &node.transform_2d {
        let live = transform_2d_from_data(node, transform)?;
        let Some(mut target) = world.get_component_mut::<Transform2D>(entity) else {
            return Err(RuntimeSnapshotError::MissingTransform2D {
                id: node.id,
                name: node.name.to_string(),
            });
        };
        if target.local_position() != live.local_position()
            || target.local_rotation() != live.local_rotation()
            || target.local_scale() != live.local_scale()
        {
            *target = live;
            changed = true;
        }
    }

    Ok(changed)
}

fn local_transform_3d_from_data(
    node: &NodeData,
    transform: &TransformData3D,
) -> Result<Transform3D, RuntimeSnapshotError> {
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
        return Err(RuntimeSnapshotError::NonNormalizableRotation3D {
            id: node.id,
            name: node.name.to_string(),
        });
    }
    Ok(Transform3D::identity()
        .with_local_position(Vector3::new(
            transform.position[0],
            transform.position[1],
            transform.position[2],
        ))
        .with_local_rotation(rotation.normalize().to_script())
        .with_local_scale(Vector3::new(transform.scale[0], transform.scale[1], transform.scale[2])))
}

fn transform_2d_from_data(node: &NodeData, transform: &TransformData2D) -> Result<Transform2D, RuntimeSnapshotError> {
    validate_finite(node, "position", &transform.position)?;
    validate_finite(node, "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(RuntimeSnapshotError::NonFiniteRotation2D {
            id: node.id,
            name: node.name.to_string(),
        });
    }
    Ok(Transform2D::identity()
        .with_local_position(Vector2::new(transform.position[0], transform.position[1]))
        .with_local_rotation(transform.rotation)
        .with_local_scale(Vector2::new(transform.scale[0], transform.scale[1])))
}

fn validate_finite<const N: usize>(
    node: &NodeData,
    field: &'static str,
    values: &[f32; N],
) -> Result<(), RuntimeSnapshotError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(RuntimeSnapshotError::NonFiniteTransformField {
                id: node.id,
                name: node.name.to_string(),
                field,
                index,
            });
        }
    }
    Ok(())
}
