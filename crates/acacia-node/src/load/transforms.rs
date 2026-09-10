#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use uuid::Uuid;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::error::NodeError;

#[cfg(feature = "dimension-2d")]
use crate::file::TransformData2D;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;

#[cfg(feature = "dimension-3d")]
use crate::file::TransformData3D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

#[cfg(feature = "dimension-3d")]
const MIN_QUAT_LENGTH_SQUARED: f32 = 1.0e-12;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn transform_error(
    node_id: Uuid,
    component: &'static str,
    message: impl Into<String>,
) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("node {node_id}: {}", message.into()),
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn validate_finite_array<const N: usize>(
    node_id: Uuid,
    component: &'static str,
    field: &str,
    values: &[f32; N],
) -> Result<(), NodeError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(transform_error(
                node_id,
                component,
                format!("{field}[{index}] must be finite, got {value}"),
            ));
        }
    }
    Ok(())
}

#[cfg(feature = "dimension-3d")]
fn normalize_rotation(node_id: Uuid, rotation: [f32; 4]) -> Result<Quat, NodeError> {
    validate_finite_array(node_id, "LocalTransform3D", "rotation", &rotation)?;
    let quat = Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
    if !quat.length_squared().is_finite() || quat.length_squared() <= MIN_QUAT_LENGTH_SQUARED {
        return Err(transform_error(
            node_id,
            "LocalTransform3D",
            "rotation quaternion must have finite non-zero length",
        ));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "dimension-3d")]
pub(crate) fn local_transform_from_data(
    node_id: Uuid,
    transform: &TransformData3D,
) -> Result<LocalTransform3D, NodeError> {
    validate_finite_array(node_id, "LocalTransform3D", "position", &transform.position)?;
    validate_finite_array(node_id, "LocalTransform3D", "scale", &transform.scale)?;
    Ok(LocalTransform3D {
        position: Vec3::from_array(transform.position),
        rotation: normalize_rotation(node_id, transform.rotation)?,
        scale: Vec3::from_array(transform.scale),
    })
}

#[cfg(feature = "dimension-2d")]
pub(crate) fn local_transform_2d_from_data(
    node_id: Uuid,
    transform: &TransformData2D,
) -> Result<LocalTransform2D, NodeError> {
    validate_finite_array(node_id, "LocalTransform2D", "position", &transform.position)?;
    validate_finite_array(node_id, "LocalTransform2D", "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(transform_error(
            node_id,
            "LocalTransform2D",
            format!("rotation must be finite, got {}", transform.rotation),
        ));
    }
    Ok(LocalTransform2D {
        position: Vec2::from_array(transform.position),
        rotation: transform.rotation,
        scale: Vec2::from_array(transform.scale),
    })
}

#[cfg(feature = "dimension-3d")]
pub(crate) fn validate_root_transform_override(
    node_id: Uuid,
    transform: LocalTransform3D,
) -> Result<LocalTransform3D, NodeError> {
    validate_finite_array(
        node_id,
        "LocalTransform3D",
        "root_transform.position",
        &transform.position.to_array(),
    )?;
    validate_finite_array(
        node_id,
        "LocalTransform3D",
        "root_transform.scale",
        &transform.scale.to_array(),
    )?;
    Ok(LocalTransform3D {
        position: transform.position,
        rotation: normalize_rotation(node_id, transform.rotation.to_array())?,
        scale: transform.scale,
    })
}

#[cfg(feature = "dimension-2d")]
pub(crate) fn validate_root_transform_2d_override(
    node_id: Uuid,
    transform: LocalTransform2D,
) -> Result<LocalTransform2D, NodeError> {
    validate_finite_array(
        node_id,
        "LocalTransform2D",
        "root_transform.position",
        &transform.position.to_array(),
    )?;
    validate_finite_array(
        node_id,
        "LocalTransform2D",
        "root_transform.scale",
        &transform.scale.to_array(),
    )?;
    if !transform.rotation.is_finite() {
        return Err(transform_error(
            node_id,
            "LocalTransform2D",
            format!(
                "root_transform.rotation must be finite, got {}",
                transform.rotation
            ),
        ));
    }
    Ok(transform)
}
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use alloc::format;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use alloc::string::{String, ToString};
