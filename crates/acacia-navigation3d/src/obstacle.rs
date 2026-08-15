//! Obstacle shape descriptor and conservative footprint computation. The
//! footprint helper is consumed by the runtime carving pipeline
//! ([`crate::bake::carve`]); the obstacle ECS component lives in
//! [`crate::components`].

use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub use acacia_navigation_core::obstacle::ObstacleVolume;
use acacia_navigation_core::obstacle::{circle_footprint, rounded_box_footprint};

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
pub(crate) fn obstacle_footprint(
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
mod tests {
    use super::*;

    fn polygon_aabb(poly: &[Vec2]) -> (Vec2, Vec2) {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for v in poly {
            min = min.min(*v);
            max = max.max(*v);
        }
        (min, max)
    }

    #[test]
    fn box_footprint_expanded_by_agent_radius_has_correct_aabb() {
        // 2x2 box centered at origin (half-extents (1,?,1)), agent radius 0.5
        // => expanded footprint AABB is (-1.5, -1.5) .. (1.5, 1.5).
        let volumes = obstacle_footprint(
            &ObstacleShape3D::Box {
                half_extents: Vec3::new(1.0, 1.0, 1.0),
            },
            Vec3::ZERO,
            Quat::IDENTITY,
            0.5,
        );
        assert_eq!(volumes.len(), 1);
        let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
        let eps = 1e-4_f32;
        assert!((mn.x + 1.5).abs() < eps, "min x expected -1.5 got {}", mn.x);
        assert!((mn.y + 1.5).abs() < eps, "min z expected -1.5 got {}", mn.y);
        assert!((mx.x - 1.5).abs() < eps, "max x expected 1.5 got {}", mx.x);
        assert!((mx.y - 1.5).abs() < eps, "max z expected 1.5 got {}", mx.y);
        // Y extent of an axis-aligned box centered at origin with half-Y=1
        // is exactly [-1, 1].
        assert!(
            (volumes[0].y_min + 1.0).abs() < eps,
            "y_min {}",
            volumes[0].y_min
        );
        assert!(
            (volumes[0].y_max - 1.0).abs() < eps,
            "y_max {}",
            volumes[0].y_max
        );
    }

    #[test]
    fn cylinder_footprint_is_16_gon() {
        // Cylinder radius 1.0 expanded by 0.5 => 16-vertex polygon at
        // approximate world-space radius 1.5 from the center.
        let volumes = obstacle_footprint(
            &ObstacleShape3D::Cylinder {
                radius: 1.0,
                height: 2.0,
            },
            Vec3::new(2.0, 0.0, 3.0),
            Quat::IDENTITY,
            0.5,
        );
        assert_eq!(volumes.len(), 1);
        let poly = &volumes[0].footprint_xz;
        assert_eq!(poly.len(), 16);
        for v in poly {
            let d = (*v - Vec2::new(2.0, 3.0)).length();
            assert!(
                (d - 1.5).abs() < 1e-4,
                "vertex at distance {} expected 1.5",
                d
            );
        }
        // Cylinder height 2.0 centered on pos.y=0 => Y extent [-1, 1].
        assert!(
            (volumes[0].y_min + 1.0).abs() < 1e-4,
            "y_min {}",
            volumes[0].y_min
        );
        assert!(
            (volumes[0].y_max - 1.0).abs() < 1e-4,
            "y_max {}",
            volumes[0].y_max
        );
    }

    #[test]
    fn box_footprint_with_zero_radius_collapses_to_rectangle_corners() {
        let volumes = obstacle_footprint(
            &ObstacleShape3D::Box {
                half_extents: Vec3::new(2.0, 1.0, 1.0),
            },
            Vec3::new(5.0, 0.0, 7.0),
            Quat::IDENTITY,
            0.0,
        );
        let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
        assert!((mn.x - 3.0).abs() < 1e-4);
        assert!((mx.x - 7.0).abs() < 1e-4);
        assert!((mn.y - 6.0).abs() < 1e-4);
        assert!((mx.y - 8.0).abs() < 1e-4);
    }

    #[test]
    fn box_footprint_rotates_with_quat() {
        // Rotate a 4x2 box (half-extents (2,?,1)) by 90 degrees about Y.
        // With agent_radius=0 the AABB should swap extents.
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let volumes = obstacle_footprint(
            &ObstacleShape3D::Box {
                half_extents: Vec3::new(2.0, 1.0, 1.0),
            },
            Vec3::ZERO,
            rot,
            0.0,
        );
        let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
        // After 90-deg yaw the box's x-extent becomes z-extent.
        // Allow small slack for floating-point rotation precision.
        assert!((mx.x - 1.0).abs() < 1e-4, "max x {}", mx.x);
        assert!((mn.x + 1.0).abs() < 1e-4, "min x {}", mn.x);
        assert!((mx.y - 2.0).abs() < 1e-4, "max z {}", mx.y);
        assert!((mn.y + 2.0).abs() < 1e-4, "min z {}", mn.y);
    }
}
