use acacia_core::Entity;
use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};
use acacia_node::{NodeData, TransformData2D, TransformData3D};
use glam::{Quat, Vec2, Vec3};

pub(super) fn apply_live_node_transform(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
) -> Result<bool, String> {
    let mut changed = false;
    if let Some(transform) = &node.transform_3d {
        let live = local_transform_3d_from_data(node, transform)?;
        let Some(target) = world.get_component_mut::<LocalTransform3D>(entity) else {
            return Err(format!(
                "runtime node {} ({}) has a 3D transform, but the render entity has no LocalTransform3D",
                node.id, node.name
            ));
        };
        if target.position != live.position
            || target.rotation != live.rotation
            || target.scale != live.scale
        {
            *target = live;
            changed = true;
        }
    }

    if let Some(transform) = &node.transform_2d {
        let live = local_transform_2d_from_data(node, transform)?;
        let Some(target) = world.get_component_mut::<LocalTransform2D>(entity) else {
            return Err(format!(
                "runtime node {} ({}) has a 2D transform, but the render entity has no LocalTransform2D",
                node.id, node.name
            ));
        };
        if target.position != live.position
            || target.rotation != live.rotation
            || target.scale != live.scale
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
) -> Result<LocalTransform3D, String> {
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
        return Err(format!(
            "runtime node {} ({}) has a non-normalizable 3D rotation",
            node.id, node.name
        ));
    }
    Ok(LocalTransform3D {
        position: Vec3::new(
            transform.position[0],
            transform.position[1],
            transform.position[2],
        ),
        rotation: rotation.normalize(),
        scale: Vec3::new(transform.scale[0], transform.scale[1], transform.scale[2]),
    })
}

fn local_transform_2d_from_data(
    node: &NodeData,
    transform: &TransformData2D,
) -> Result<LocalTransform2D, String> {
    validate_finite(node, "position", &transform.position)?;
    validate_finite(node, "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(format!(
            "runtime node {} ({}) transform rotation must be finite",
            node.id, node.name
        ));
    }
    Ok(LocalTransform2D {
        position: Vec2::new(transform.position[0], transform.position[1]),
        rotation: transform.rotation,
        scale: Vec2::new(transform.scale[0], transform.scale[1]),
    })
}

fn validate_finite<const N: usize>(
    node: &NodeData,
    field: &str,
    values: &[f32; N],
) -> Result<(), String> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(format!(
                "runtime node {} ({}) transform {field}[{index}] must be finite",
                node.id, node.name
            ));
        }
    }
    Ok(())
}
