//! Shared obstacle volume passed to runtime navmesh carving.

use acacia_core::Entity;
use glam::{Vec2, Vec3};

const BOX_CORNER_SEGMENTS: usize = 8;
const CIRCLE_SEGMENTS: usize = 16;

/// A conservative navigation-plane footprint and its world-space height span.
#[derive(Clone, Debug, PartialEq)]
pub struct ObstacleVolume {
    /// CCW convex polygon on the XZ plane, expanded by the agent radius.
    pub footprint_xz: Vec<Vec2>,
    /// World-space Y minimum of the obstacle's extent.
    pub y_min: f32,
    /// World-space Y maximum of the obstacle's extent.
    pub y_max: f32,
}

/// Dimension-neutral observation consumed by the shared carving coordinator.
pub trait ObservedNavigationObstacle {
    fn entity(&self) -> Entity;
    fn navigation_position(&self) -> Vec3;
    fn carve_enabled(&self) -> bool;
    fn carve_move_threshold(&self) -> f32;
    fn carving_volumes(&self, agent_radius: f32) -> Vec<ObstacleVolume>;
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

/// Build a CCW polygon for a rectangle with rounded corners.
#[doc(hidden)]
pub fn rounded_box_footprint(
    center: Vec2,
    half_extents: Vec2,
    rotation: f32,
    radius: f32,
) -> Vec<Vec2> {
    let half_extents = half_extents.max(Vec2::ZERO);
    let radius = radius.max(0.0);
    let (sin_rotation, cos_rotation) = rotation.sin_cos();
    let corners = [
        Vec2::new(half_extents.x, half_extents.y),
        Vec2::new(-half_extents.x, half_extents.y),
        Vec2::new(-half_extents.x, -half_extents.y),
        Vec2::new(half_extents.x, -half_extents.y),
    ];
    let normals = [
        Vec2::new(1.0, 1.0).normalize(),
        Vec2::new(-1.0, 1.0).normalize(),
        Vec2::new(-1.0, -1.0).normalize(),
        Vec2::new(1.0, -1.0).normalize(),
    ];
    let mut footprint = Vec::with_capacity(4 * (BOX_CORNER_SEGMENTS + 1));
    for (corner, normal) in corners.into_iter().zip(normals) {
        let start_angle = normal.y.atan2(normal.x) - std::f32::consts::FRAC_PI_4;
        for segment in 0..=BOX_CORNER_SEGMENTS {
            let t = segment as f32 / BOX_CORNER_SEGMENTS as f32;
            let angle = start_angle + t * std::f32::consts::FRAC_PI_2;
            let local = corner + Vec2::new(angle.cos(), angle.sin()) * radius;
            footprint.push(
                center
                    + Vec2::new(
                        cos_rotation * local.x - sin_rotation * local.y,
                        sin_rotation * local.x + cos_rotation * local.y,
                    ),
            );
        }
    }
    footprint
}

/// Build a CCW 16-gon approximating a circle.
#[doc(hidden)]
pub fn circle_footprint(center: Vec2, radius: f32) -> Vec<Vec2> {
    let radius = radius.max(0.0);
    (0..CIRCLE_SEGMENTS)
        .map(|segment| {
            let angle = segment as f32 / CIRCLE_SEGMENTS as f32 * std::f32::consts::TAU;
            center + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect()
}
