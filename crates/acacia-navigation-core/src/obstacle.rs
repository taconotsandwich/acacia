//! Obstacle shape descriptors and conservative carving volumes.

use acacia_navigation::geometry::{circle_footprint, rounded_box_footprint};
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

mod shared;

pub use shared::{ObservedNavigationObstacle, ObstacleVolume};

/// Geometric shape of a dynamic navmesh obstacle. Box and cylinder are the
/// only shapes supported by the carving pipeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ObstacleShape3D {
    /// Axis-aligned box obstacle defined by half-extents.
    Box {
        /// Half-extents along (x, y, z).
        half_extents: Vec3,
    },
    /// Vertical cylinder obstacle.
    Cylinder {
        /// Cylinder radius.
        radius: f32,
        /// Cylinder height.
        height: f32,
    },
}

impl Default for ObstacleShape3D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vec3::splat(0.5),
        }
    }
}

/// Compute the conservative XZ footprint of an obstacle, expanded by
/// `agent_radius` per spec §12, alongside its world-space Y extent.
/// Returns one or more [`ObstacleVolume`]s ready to be fed to the carving
/// pipeline.
///
/// For boxes the XZ component is a rotated rectangle with quarter-circle
/// corners (rounded by `agent_radius`), and the Y extent is the
/// rotated-AABB Y span so off-axis rotations still cover the box's full
/// vertical reach. For cylinders the XZ component is a 16-gon
/// approximation of the expanded disc, and the Y extent is centered on
/// `transform_pos.y` (`pos.y +/- height/2`).
///
/// Returning a `Vec<ObstacleVolume>` keeps the door open for future shape
/// types that decompose into multiple convex pieces; today's box and
/// cylinder both return a single volume.
#[doc(hidden)]
pub fn obstacle_footprint(
    shape: &ObstacleShape3D,
    transform_pos: Vec3,
    transform_rot: Quat,
    agent_radius: f32,
) -> Vec<ObstacleVolume> {
    let agent_radius = agent_radius.max(0.0);
    match *shape {
        ObstacleShape3D::Box { half_extents } => {
            let footprint_xz = rounded_box_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                Vec2::new(half_extents.x.max(0.0), half_extents.z.max(0.0)),
                yaw_from_quat(transform_rot),
                agent_radius,
            );
            let (y_min, y_max) = rotated_box_y_extent(
                transform_pos.y,
                Vec3::new(
                    half_extents.x.max(0.0),
                    half_extents.y.max(0.0),
                    half_extents.z.max(0.0),
                ),
                transform_rot,
            );
            vec![ObstacleVolume {
                footprint_xz,
                y_min,
                y_max,
            }]
        }
        ObstacleShape3D::Cylinder { radius, height } => {
            let footprint_xz = circle_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                radius.max(0.0) + agent_radius,
            );
            let half_h = height.max(0.0) * 0.5;
            vec![ObstacleVolume {
                footprint_xz,
                y_min: transform_pos.y - half_h,
                y_max: transform_pos.y + half_h,
            }]
        }
    }
}

/// World-space Y extent of an OBB centered at `center_y` with the given
/// half-extents and rotation. Computes the rotated AABB on the Y axis by
/// projecting the eight box corners and taking min/max. Returns
/// `(y_min, y_max)`.
fn rotated_box_y_extent(center_y: f32, half_extents: Vec3, rot: Quat) -> (f32, f32) {
    let mut y_min = f32::INFINITY;
    let mut y_max = f32::NEG_INFINITY;
    for ix in [-1.0_f32, 1.0] {
        for iy in [-1.0_f32, 1.0] {
            for iz in [-1.0_f32, 1.0] {
                let local = Vec3::new(
                    ix * half_extents.x,
                    iy * half_extents.y,
                    iz * half_extents.z,
                );
                let world_y = (rot * local).y + center_y;
                if world_y < y_min {
                    y_min = world_y;
                }
                if world_y > y_max {
                    y_max = world_y;
                }
            }
        }
    }
    if !y_min.is_finite() || !y_max.is_finite() {
        (center_y, center_y)
    } else {
        (y_min, y_max)
    }
}

/// Extract the rotation about the world Y axis from a quaternion. Used to
/// project a 3D obstacle orientation onto the XZ plane.
fn yaw_from_quat(q: Quat) -> f32 {
    // For a unit quaternion (x, y, z, w) the rotation about Y in the YXZ
    // intrinsic order is:
    //   yaw = atan2(2*(w*y + x*z), 1 - 2*(y^2 + x^2))
    // We use the standard glam atan2 form that matches the right-handed
    // convention used elsewhere in the engine.
    let sin_y = 2.0 * (q.w * q.y + q.x * q.z);
    let cos_y = 1.0 - 2.0 * (q.y * q.y + q.x * q.x);
    sin_y.atan2(cos_y)
}

#[cfg(test)]
#[path = "tests/obstacle/mod.rs"]
mod tests;
