//! Shared obstacle volume passed to runtime navmesh carving.

use acacia_core::Entity;
use glam::{Vec2, Vec3};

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
