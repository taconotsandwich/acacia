//! Off-mesh links: authored connections between two navmesh points that are
//! not geometrically adjacent (jumps, ladders, teleporters). Represented as
//! the ECS component [`OffMeshLink`].

use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// An authored connection between two navmesh points. Attached to a node as
/// an ECS component or stored directly inside a baked navmesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
pub struct OffMeshLink {
    /// Start position (must be on or near the navmesh).
    pub start: Vec3,
    /// End position (must be on or near the navmesh).
    pub end: Vec3,
    /// Whether the link is bidirectional.
    pub bidirectional: bool,
    /// Area type for cost calculation.
    pub area: u8,
    /// Width of the link (agents wider than this cannot use it).
    pub width: f32,
    /// User-defined tag for gameplay logic (e.g., "jump", "ladder", "teleport").
    pub tag: String,
}

impl Default for OffMeshLink {
    fn default() -> Self {
        Self {
            start: Vec3::ZERO,
            end: Vec3::ZERO,
            bidirectional: false,
            area: acacia_navigation::area::AREA_JUMP,
            width: 0.5,
            tag: String::new(),
        }
    }
}
