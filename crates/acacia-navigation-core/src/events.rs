//! Shared off-mesh-link traversal events emitted by dimension-owned agents.

use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;

/// Fired when an agent arrives at the start of an off-mesh link.
#[derive(Debug, Clone, PartialEq)]
pub struct OffMeshLinkTraversal {
    /// Entity that arrived at the link start.
    pub entity: Entity,
    /// World-space start position of the link (where the agent currently is).
    pub link_start: Vec3,
    /// World-space end position of the link (where the agent will resume).
    pub link_end: Vec3,
    /// User-defined gameplay tag from the authored link.
    pub tag: String,
    /// Whether the link is bidirectional.
    pub bidirectional: bool,
}

impl Event for OffMeshLinkTraversal {}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
