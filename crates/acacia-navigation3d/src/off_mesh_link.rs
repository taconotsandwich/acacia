//! Off-mesh links: authored connections between two navmesh points that are
//! not geometrically adjacent (jumps, ladders, teleporters). Represented as
//! the ECS component [`OffMeshLink`].

use acacia_core::Vector3;
use acacia_ecs::Component;
use acacia_navigation::area::NavAreaId;
use serde::{Deserialize, Serialize};

/// An authored connection between two navmesh points. Attached to a node as
/// an ECS component or stored directly inside a baked navmesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
pub struct OffMeshLink {
    /// Start position (must be on or near the navmesh).
    pub(crate) start: Vector3,
    /// End position (must be on or near the navmesh).
    pub(crate) end: Vector3,
    /// Whether the link is bidirectional.
    pub(crate) bidirectional: bool,
    /// Area type for cost calculation.
    pub(crate) area: NavAreaId,
    /// Width of the link (agents wider than this cannot use it).
    pub(crate) width: f32,
    /// User-defined tag for gameplay logic (e.g., "jump", "ladder", "teleport").
    pub(crate) tag: String,
}

impl OffMeshLink {
    pub fn start(&self) -> Vector3 {
        self.start
    }

    pub fn with_start(mut self, value: Vector3) -> Self {
        self.start = value;
        self
    }

    pub fn end(&self) -> Vector3 {
        self.end
    }

    pub fn with_end(mut self, value: Vector3) -> Self {
        self.end = value;
        self
    }

    pub fn bidirectional(&self) -> bool {
        self.bidirectional
    }

    pub fn with_bidirectional(mut self, value: bool) -> Self {
        self.bidirectional = value;
        self
    }

    pub fn area(&self) -> NavAreaId {
        self.area
    }

    pub fn with_area(mut self, value: NavAreaId) -> Self {
        self.area = value;
        self
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn with_width(mut self, value: f32) -> Self {
        self.width = value;
        self
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn with_tag(mut self, value: String) -> Self {
        self.tag = value;
        self
    }
}

impl Default for OffMeshLink {
    fn default() -> Self {
        Self {
            start: Vector3::ZERO,
            end: Vector3::ZERO,
            bidirectional: false,
            area: NavAreaId(acacia_navigation::area::AREA_JUMP),
            width: 0.5,
            tag: String::new(),
        }
    }
}
