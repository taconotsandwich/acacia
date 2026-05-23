//! Obstacle shape descriptor. The full obstacle ECS component lives in
//! [`crate::components`]; this module exists only to satisfy spec layout.

use glam::Vec3;
use serde::{Deserialize, Serialize};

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
