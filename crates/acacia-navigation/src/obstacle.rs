//! Obstacle shape descriptor and conservative footprint computation. The
//! footprint helper is consumed by the runtime carving pipeline
//! ([`crate::bake::carve`]); the obstacle ECS component lives in
//! [`crate::components`].

use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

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
pub enum ObstacleShape {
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

impl Default for ObstacleShape {
    fn default() -> Self {
        Self::Box {
            half_extents: Vec3::splat(0.5),
        }
    }
}

/// Compute the conservative XZ footprint of an obstacle, expanded by
/// `agent_radius` per spec §12. Returns one or more convex polygons in
/// counter-clockwise order on the XZ plane.
///
/// For boxes the result is a rotated rectangle with quarter-circle corners
/// (rounded by `agent_radius`). For cylinders the result is a 16-gon
/// approximation of the expanded disc. The Y axis is ignored: obstacles
/// always carve their full vertical extent. Per-floor carving for
/// multi-storey navmeshes is deferred.
///
/// Returning a `Vec<Vec<Vec2>>` keeps the door open for future shape types
/// that decompose into multiple convex pieces; today's box and cylinder
/// both return a single polygon.
pub(crate) fn obstacle_footprint(
    shape: &ObstacleShape,
    transform_pos: Vec3,
    transform_rot: Quat,
    agent_radius: f32,
) -> Vec<Vec<Vec2>> {
    let agent_radius = agent_radius.max(0.0);
    match *shape {
        ObstacleShape::Box { half_extents } => {
            vec![box_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                Vec2::new(half_extents.x.max(0.0), half_extents.z.max(0.0)),
                transform_rot,
                agent_radius,
            )]
        }
        ObstacleShape::Cylinder { radius, .. } => {
            vec![cylinder_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                radius.max(0.0) + agent_radius,
            )]
        }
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
        let footprints = obstacle_footprint(
            &ObstacleShape::Box {
                half_extents: Vec3::new(1.0, 1.0, 1.0),
            },
            Vec3::ZERO,
            Quat::IDENTITY,
            0.5,
        );
        assert_eq!(footprints.len(), 1);
        let (mn, mx) = polygon_aabb(&footprints[0]);
        let eps = 1e-4_f32;
        assert!((mn.x + 1.5).abs() < eps, "min x expected -1.5 got {}", mn.x);
        assert!((mn.y + 1.5).abs() < eps, "min z expected -1.5 got {}", mn.y);
        assert!((mx.x - 1.5).abs() < eps, "max x expected 1.5 got {}", mx.x);
        assert!((mx.y - 1.5).abs() < eps, "max z expected 1.5 got {}", mx.y);
    }

    #[test]
    fn cylinder_footprint_is_16_gon() {
        // Cylinder radius 1.0 expanded by 0.5 => 16-vertex polygon at
        // approximate world-space radius 1.5 from the center.
        let footprints = obstacle_footprint(
            &ObstacleShape::Cylinder {
                radius: 1.0,
                height: 2.0,
            },
            Vec3::new(2.0, 0.0, 3.0),
            Quat::IDENTITY,
            0.5,
        );
        assert_eq!(footprints.len(), 1);
        let poly = &footprints[0];
        assert_eq!(poly.len(), 16);
        for v in poly {
            let d = (*v - Vec2::new(2.0, 3.0)).length();
            assert!(
                (d - 1.5).abs() < 1e-4,
                "vertex at distance {} expected 1.5",
                d
            );
        }
    }

    #[test]
    fn box_footprint_with_zero_radius_collapses_to_rectangle_corners() {
        let footprints = obstacle_footprint(
            &ObstacleShape::Box {
                half_extents: Vec3::new(2.0, 1.0, 1.0),
            },
            Vec3::new(5.0, 0.0, 7.0),
            Quat::IDENTITY,
            0.0,
        );
        let (mn, mx) = polygon_aabb(&footprints[0]);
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
        let footprints = obstacle_footprint(
            &ObstacleShape::Box {
                half_extents: Vec3::new(2.0, 1.0, 1.0),
            },
            Vec3::ZERO,
            rot,
            0.0,
        );
        let (mn, mx) = polygon_aabb(&footprints[0]);
        // After 90-deg yaw the box's x-extent becomes z-extent.
        // Allow small slack for floating-point rotation precision.
        assert!((mx.x - 1.0).abs() < 1e-4, "max x {}", mx.x);
        assert!((mn.x + 1.0).abs() < 1e-4, "min x {}", mn.x);
        assert!((mx.y - 2.0).abs() < 1e-4, "max z {}", mx.y);
        assert!((mn.y + 2.0).abs() < 1e-4, "min z {}", mn.y);
    }
}
