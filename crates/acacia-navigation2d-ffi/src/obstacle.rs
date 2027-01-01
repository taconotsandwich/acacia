//! The settings of `NavMeshObstacle2D` behind `NavMeshObstacle2D.cs`.

use acacia_core::Vector2;
use acacia_ffi_abi::{In, Out};
use acacia_navigation::component::NavObstacleError;
use acacia_navigation_ffi::component::{read_settings, write_settings};
use acacia_navigation2d::{NavMeshObstacle2D, ObstacleShape2D};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use crate::agent::{vec2_from_ffi, vec2_to_ffi};

const OVERLAY_KEY: &str = "NavMeshObstacle2D";
const MISSING_OBSTACLE: &str = "entity has no NavMeshObstacle2D";
const SHAPE_BOX: u8 = 0;
const SHAPE_CIRCLE: u8 = 1;

/// The settings of a `NavMeshObstacle2D`. `shape_kind` 0 is a box of `half_extents`, 1 is a
/// circle of `radius`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshObstacle2D {
    pub half_extents: FfiVec2,
    pub radius: f32,
    pub carve_move_threshold: f32,
    pub shape_kind: u8,
    pub carve: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

fn obstacle_to_ffi(obstacle: &NavMeshObstacle2D) -> FfiNavMeshObstacle2D {
    let (shape_kind, half_extents, radius) = match obstacle.shape() {
        ObstacleShape2D::Box { half_extents, .. } => (SHAPE_BOX, *half_extents, 0.0),
        ObstacleShape2D::Circle { radius, .. } => (SHAPE_CIRCLE, Vector2::ZERO, *radius),
        _ => (u8::MAX, Vector2::ZERO, 0.0),
    };
    FfiNavMeshObstacle2D {
        half_extents: vec2_to_ffi(half_extents),
        radius,
        carve_move_threshold: obstacle.carve_move_threshold(),
        shape_kind,
        carve: obstacle.carve() as u8,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Sets what differs from the obstacle, so a value a file brought in out of
/// range refuses only a write of that value.
fn write_obstacle(obstacle: &mut NavMeshObstacle2D, data: FfiNavMeshObstacle2D) -> Result<(), NavObstacleError> {
    let shape = match data.shape_kind {
        SHAPE_BOX => ObstacleShape2D::box_shape(vec2_from_ffi(data.half_extents)),
        SHAPE_CIRCLE => ObstacleShape2D::circle(data.radius),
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

/// Copy the settings of the entity's NavMeshObstacle2D into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_obstacle2d_get(entity: FfiEntity, out: Out<'_, FfiNavMeshObstacle2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_settings(entity, OVERLAY_KEY, MISSING_OBSTACLE, out, obstacle_to_ffi))
}

/// Overwrite the settings of the entity's NavMeshObstacle2D, or change nothing when one
/// of them is out of its range.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_obstacle2d_set(entity: FfiEntity, data: In<'_, FfiNavMeshObstacle2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_settings(entity, OVERLAY_KEY, MISSING_OBSTACLE, data, write_obstacle))
}
