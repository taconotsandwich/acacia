//! Off-mesh links: authored connections between two navmesh points that are
//! not geometrically adjacent (jumps, ladders, teleporters). Represented both
//! as an ECS component (`OffMeshLink`) and a lightweight FFI-friendly mirror
//! (`OffMeshLinkData`).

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

/// Lightweight, FFI-friendly mirror of [`OffMeshLink`]. Mirrors the C# struct
/// of the same name. Used when crossing the FFI boundary so the C# side does
/// not need to allocate a `String`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OffMeshLinkData {
    /// Start position on the navmesh.
    pub start_position: Vec3,
    /// End position on the navmesh.
    pub end_position: Vec3,
    /// User-defined tag for gameplay logic.
    pub tag: String,
    /// Whether the link is bidirectional.
    pub is_bidirectional: bool,
}

impl From<&OffMeshLink> for OffMeshLinkData {
    fn from(link: &OffMeshLink) -> Self {
        Self {
            start_position: link.start,
            end_position: link.end,
            tag: link.tag.clone(),
            is_bidirectional: link.bidirectional,
        }
    }
}

impl Default for OffMeshLinkData {
    fn default() -> Self {
        Self {
            start_position: Vec3::ZERO,
            end_position: Vec3::ZERO,
            tag: String::new(),
            is_bidirectional: false,
        }
    }
}
