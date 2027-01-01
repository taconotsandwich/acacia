#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use uuid::Uuid;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::error::NodeError;

#[cfg(feature = "dimension-2d")]
use crate::file::transforms::TransformData2D;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::Transform2D;

#[cfg(feature = "dimension-3d")]
use crate::file::transforms::TransformData3D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::Transform3D;
#[cfg(feature = "dimension-3d")]
use glam::Quat;

#[cfg(feature = "dimension-3d")]
const MIN_QUAT_LENGTH_SQUARED: f32 = 1.0e-12;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn transform_error(node_id: Uuid, component: &'static str, message: impl Into<String>) -> NodeError {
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
    validate_finite_array(node_id, "Transform3D", "rotation", &rotation)?;
    let quat = Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
    if !quat.length_squared().is_finite() || quat.length_squared() <= MIN_QUAT_LENGTH_SQUARED {
        return Err(transform_error(
            node_id,
            "Transform3D",
            "rotation quaternion must have finite non-zero length",
        ));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "dimension-3d")]
pub fn transform_from_data(node_id: Uuid, transform: &TransformData3D) -> Result<Transform3D, NodeError> {
    validate_finite_array(node_id, "Transform3D", "position", &transform.position)?;
    validate_finite_array(node_id, "Transform3D", "scale", &transform.scale)?;
    Ok(Transform3D::identity()
        .with_local_position(Vector3::from_array(transform.position))
        .with_local_rotation(normalize_rotation(node_id, transform.rotation)?.to_script())
        .with_local_scale(Vector3::from_array(transform.scale)))
}

#[cfg(feature = "dimension-2d")]
pub fn transform_2d_from_data(node_id: Uuid, transform: &TransformData2D) -> Result<Transform2D, NodeError> {
    validate_finite_array(node_id, "Transform2D", "position", &transform.position)?;
    validate_finite_array(node_id, "Transform2D", "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(transform_error(
            node_id,
            "Transform2D",
            format!("rotation must be finite, got {}", transform.rotation),
        ));
    }
    Ok(Transform2D::identity()
        .with_local_position(Vector2::from_array(transform.position))
        .with_local_rotation(transform.rotation)
        .with_local_scale(Vector2::from_array(transform.scale)))
}

#[cfg(feature = "dimension-3d")]
pub fn validate_root_transform_override(node_id: Uuid, transform: Transform3D) -> Result<Transform3D, NodeError> {
    validate_finite_array(
        node_id,
        "Transform3D",
        "root_transform.position",
        &transform.local_position().to_array(),
    )?;
    validate_finite_array(
        node_id,
        "Transform3D",
        "root_transform.scale",
        &transform.local_scale().to_array(),
    )?;
    Ok(transform.with_local_rotation(normalize_rotation(node_id, transform.local_rotation().to_array())?.to_script()))
}

#[cfg(feature = "dimension-2d")]
pub fn validate_root_transform_2d_override(node_id: Uuid, transform: Transform2D) -> Result<Transform2D, NodeError> {
    validate_finite_array(
        node_id,
        "Transform2D",
        "root_transform.position",
        &transform.local_position().to_array(),
    )?;
    validate_finite_array(
        node_id,
        "Transform2D",
        "root_transform.scale",
        &transform.local_scale().to_array(),
    )?;
    if !transform.local_rotation().is_finite() {
        return Err(transform_error(
            node_id,
            "Transform2D",
            format!(
                "root_transform.rotation must be finite, got {}",
                transform.local_rotation()
            ),
        ));
    }
    Ok(transform)
}
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use alloc::format;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use alloc::string::{String, ToString};
