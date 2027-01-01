//! The settings of `NavMeshObstacle3D` behind `NavMeshObstacle3D.cs`.

use acacia_core::Vector3;
use acacia_ffi_abi::{In, Out};
use acacia_navigation::component::NavObstacleError;
use acacia_navigation_ffi::component::{read_settings, write_settings};
use acacia_navigation3d::{NavMeshObstacle3D, ObstacleShape3D};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

use crate::agent::{vec3_from_ffi, vec3_to_ffi};

const OVERLAY_KEY: &str = "NavMeshObstacle3D";
const MISSING_OBSTACLE: &str = "entity has no NavMeshObstacle3D";
const SHAPE_BOX: u8 = 0;
const SHAPE_CYLINDER: u8 = 1;

/// The settings of a `NavMeshObstacle3D`. `shape_kind` 0 is a box of `half_extents`, 1 is a
/// cylinder of `radius` and `height`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshObstacle3D {
    pub half_extents: FfiVec3,
    pub radius: f32,
    pub height: f32,
    pub carve_move_threshold: f32,
    pub shape_kind: u8,
    pub carve: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

fn obstacle_to_ffi(obstacle: &NavMeshObstacle3D) -> FfiNavMeshObstacle3D {
    let (shape_kind, half_extents, radius, height) = match obstacle.shape() {
        ObstacleShape3D::Box { half_extents, .. } => (SHAPE_BOX, *half_extents, 0.0, 0.0),
        ObstacleShape3D::Cylinder { radius, height, .. } => (SHAPE_CYLINDER, Vector3::ZERO, *radius, *height),
        _ => (u8::MAX, Vector3::ZERO, 0.0, 0.0),
    };
    FfiNavMeshObstacle3D {
        half_extents: vec3_to_ffi(half_extents),
        radius,
        height,
        carve_move_threshold: obstacle.carve_move_threshold(),
        shape_kind,
        carve: obstacle.carve() as u8,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Sets what differs from the obstacle, so a value a file brought in out of
/// range refuses only a write of that value.
fn write_obstacle(obstacle: &mut NavMeshObstacle3D, data: FfiNavMeshObstacle3D) -> Result<(), NavObstacleError> {
    let shape = match data.shape_kind {
        SHAPE_BOX => ObstacleShape3D::box_shape(vec3_from_ffi(data.half_extents)),
        SHAPE_CYLINDER => ObstacleShape3D::cylinder(data.radius, data.height),
        _ => return Err(NavObstacleError::InvalidShape("shape_kind")),
    };
    if shape != *obstacle.shape() {
        obstacle.set_shape(shape)?;
    }
    if data.carve_move_threshold != obstacle.carve_move_threshold() {
        obstacle.set_carve_move_threshold(data.carve_move_threshold)?;
    }
    obstacle.set_carve(data.carve != 0);
    Ok(())
}

/// Copy the settings of the entity's NavMeshObstacle3D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_obstacle3d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshObstacle3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, OVERLAY_KEY, MISSING_OBSTACLE, out, obstacle_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshObstacle3D, or change nothing when one
/// of them is out of its range.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_obstacle3d_set(entity: FfiEntity, data: In<'_, FfiNavMeshObstacle3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, OVERLAY_KEY, MISSING_OBSTACLE, data, write_obstacle))
}
