//! Obstacle shape descriptor and conservative footprint computation. The
//! footprint helper is consumed by the runtime carving pipeline
//! ([`crate::bake::carve`]); the obstacle ECS component lives in
//! [`crate::components`].

use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Carving volume for a single obstacle. Combines a conservative XZ
/// footprint (expanded by `agent_radius`) with the obstacle's world-space
/// Y range, so the carving pipeline can filter polygons by floor in a
/// multi-storey navmesh.
///
/// `y_min` and `y_max` use world-space Y. Cylinders are treated as
/// vertically centered on `transform_pos.y` (i.e. `pos.y +/- height/2`),
/// matching how the RVO obstacle footprint is computed elsewhere; box
/// volumes use the rotated-AABB Y span so off-axis rotations are still
/// covered conservatively.
#[derive(Clone, Debug, PartialEq)]
pub struct ObstacleVolume {
    /// CCW convex polygon on the XZ plane, expanded by `agent_radius`.
    pub footprint_xz: Vec<Vec2>,
    /// World-space Y minimum of the obstacle's extent.
    pub y_min: f32,
    /// World-space Y maximum of the obstacle's extent.
    pub y_max: f32,
}

impl ObstacleVolume {
    /// Build an obstacle that affects every vertical layer of the navmesh.
    pub fn unbounded(footprint_xz: Vec<Vec2>) -> Self {
        Self {
            footprint_xz,
            y_min: f32::NEG_INFINITY,
            y_max: f32::INFINITY,
        }
    }
}

/// Number of segments per quarter-circle corner of a box footprint. Eight
/// segments gives a smooth approximation while keeping SAT axis counts low.
const BOX_CORNER_SEGMENTS: usize = 8;

/// Total vertex count of a cylinder footprint polygon. Sixteen segments is
/// a coarse-but-cheap approximation that matches the documented spec value.
const CYLINDER_SEGMENTS: usize = 16;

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
            let footprint_xz = box_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                Vec2::new(half_extents.x.max(0.0), half_extents.z.max(0.0)),
                transform_rot,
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
            let footprint_xz = cylinder_footprint(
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

/// Build a CCW polygon for a rotated rectangle with rounded corners.
///
/// The rectangle is centered at `center_xz` with half-extents `half_xz`,
/// rotated about Y by the yaw extracted from `rot`, and inflated by
/// `agent_radius`. Each corner is approximated by [`BOX_CORNER_SEGMENTS`]
/// segments.
fn box_footprint(center_xz: Vec2, half_xz: Vec2, rot: Quat, agent_radius: f32) -> Vec<Vec2> {
    let yaw = yaw_from_quat(rot);
    let (sin_y, cos_y) = yaw.sin_cos();

    // The four corners of the unexpanded rectangle in local (rotated) space,
    // in CCW order starting from the +x,+z corner.
    let local_corners = [
        Vec2::new(half_xz.x, half_xz.y),
        Vec2::new(-half_xz.x, half_xz.y),
        Vec2::new(-half_xz.x, -half_xz.y),
        Vec2::new(half_xz.x, -half_xz.y),
    ];

    // Outward direction at each corner (diagonal of the corner quadrant).
    // These are the start/end normals for the quarter-circle arcs.
    let corner_normals = [
        Vec2::new(1.0, 1.0).normalize(),
        Vec2::new(-1.0, 1.0).normalize(),
        Vec2::new(-1.0, -1.0).normalize(),
        Vec2::new(1.0, -1.0).normalize(),
    ];

    // For each corner emit a fan of (BOX_CORNER_SEGMENTS + 1) points along
    // the quarter-circle from the previous edge's outward normal to the next
    // edge's outward normal. With agent_radius=0 the arc collapses to a
    // single point at the rectangle corner.
    let mut out: Vec<Vec2> = Vec::with_capacity(4 * (BOX_CORNER_SEGMENTS + 1));
    for i in 0..4 {
        let corner = local_corners[i];
        // The arc spans from the outward normal of the edge entering this
        // corner to the outward normal of the edge leaving it. For a CCW
        // rectangle that's a 90-degree sweep centered on `corner_normals[i]`.
        let center_dir = corner_normals[i];
        // Sweep -45 deg .. +45 deg around `center_dir`, in CCW direction.
        let start_angle = center_dir.y.atan2(center_dir.x) - std::f32::consts::FRAC_PI_4;
        for s in 0..=BOX_CORNER_SEGMENTS {
            let t = s as f32 / BOX_CORNER_SEGMENTS as f32;
            let angle = start_angle + t * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::new(angle.cos(), angle.sin());
            let local = corner + dir * agent_radius;
            // Rotate by yaw into world space, then translate to center.
            let world = Vec2::new(
                cos_y * local.x - sin_y * local.y,
                sin_y * local.x + cos_y * local.y,
            ) + center_xz;
            out.push(world);
        }
    }
    out
}

/// Build a CCW 16-gon approximating a circle of radius `radius` centered at
/// `center_xz`.
fn cylinder_footprint(center_xz: Vec2, radius: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(CYLINDER_SEGMENTS);
    for i in 0..CYLINDER_SEGMENTS {
        let t = i as f32 / CYLINDER_SEGMENTS as f32;
        let angle = t * std::f32::consts::TAU;
        out.push(center_xz + Vec2::new(angle.cos(), angle.sin()) * radius);
    }
    out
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
