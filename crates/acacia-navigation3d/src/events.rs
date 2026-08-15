//! 3D navigation events. The agent system fires [`OffMeshLinkTraversal`] when an
//! agent reaches the start of an off-mesh link; scripts then perform whatever
//! traversal logic they want (animation, teleport, ...) and call
//! [`crate::NavMeshAgent3D::complete_off_mesh_link`] to resume pathing. See spec §3.

use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;

/// Fired when a [`NavMeshAgent3D`](crate::components::NavMeshAgent3D) arrives at
/// the start of an off-mesh link. The agent pauses movement on the navmesh
/// and waits for `complete_off_mesh_link()` (or its C# equivalent
/// `CompleteOffMeshLink()`) before resuming pathing toward the destination.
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
mod tests {
    use super::*;

    #[test]
    fn event_can_be_constructed() {
        let event = OffMeshLinkTraversal {
            entity: Entity::new(1, 1),
            link_start: Vec3::ZERO,
            link_end: Vec3::new(0.0, 0.0, 5.0),
            tag: "jump".to_string(),
            bidirectional: false,
        };
        assert_eq!(event.tag, "jump");
        assert!(!event.bidirectional);
    }
}
