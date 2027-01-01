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

/// Why an [`OffMeshLink`] setter or script call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum OffMeshLinkError {
    /// The named end has a component that is NaN or infinite.
    #[error("{0} must contain only finite values")]
    NotFinite(&'static str),
    #[error("width must be finite and positive, got {0}")]
    InvalidWidth(f32),
    /// The node is dead or has no off-mesh link.
    #[error("the node is dead or has no off-mesh link")]
    MissingLink,
}

impl OffMeshLink {
    pub fn start(&self) -> Vector3 {
        self.start
    }

    /// Refuses a point with a component that is NaN or infinite.
    pub fn set_start(&mut self, value: Vector3) -> Result<(), OffMeshLinkError> {
        self.start = finite_end(value, "start")?;
        Ok(())
    }

    pub fn with_start(mut self, value: Vector3) -> Result<Self, OffMeshLinkError> {
        self.set_start(value)?;
        Ok(self)
    }

    pub fn end(&self) -> Vector3 {
        self.end
    }

    /// Refuses a point with a component that is NaN or infinite.
    pub fn set_end(&mut self, value: Vector3) -> Result<(), OffMeshLinkError> {
        self.end = finite_end(value, "end")?;
        Ok(())
    }

    pub fn with_end(mut self, value: Vector3) -> Result<Self, OffMeshLinkError> {
        self.set_end(value)?;
        Ok(self)
    }

    pub fn bidirectional(&self) -> bool {
        self.bidirectional
    }

    pub fn set_bidirectional(&mut self, value: bool) {
        self.bidirectional = value;
    }

    pub fn with_bidirectional(mut self, value: bool) -> Self {
        self.set_bidirectional(value);
        self
    }

    pub fn area(&self) -> NavAreaId {
        self.area
    }

    pub fn set_area(&mut self, value: NavAreaId) {
        self.area = value;
    }

    pub fn with_area(mut self, value: NavAreaId) -> Self {
        self.set_area(value);
        self
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    /// Refuses a width that is not finite and positive.
    pub fn set_width(&mut self, value: f32) -> Result<(), OffMeshLinkError> {
        if !value.is_finite() || value <= 0.0 {
            return Err(OffMeshLinkError::InvalidWidth(value));
        }
        self.width = value;
        Ok(())
    }

    pub fn with_width(mut self, value: f32) -> Result<Self, OffMeshLinkError> {
        self.set_width(value)?;
        Ok(self)
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn set_tag(&mut self, value: String) {
        self.tag = value;
    }

    pub fn with_tag(mut self, value: String) -> Self {
        self.set_tag(value);
        self
    }
}

fn finite_end(value: Vector3, name: &'static str) -> Result<Vector3, OffMeshLinkError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(OffMeshLinkError::NotFinite(name))
    }
}

#[cfg(test)]
#[path = "tests/off_mesh_link/mod.rs"]
mod tests;

impl Default for OffMeshLink {
    fn default() -> Self {
        Self {
            start: Vector3::ZERO,
            end: Vector3::ZERO,
            bidirectional: false,
            area: NavAreaId::JUMP,
            width: 0.5,
            tag: String::new(),
        }
    }
}
