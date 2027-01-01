//! Teleporting a 3D agent onto its navmesh.

use acacia_core::{Entity, Vector3};
use acacia_ecs::{Parent, Transform3D, TransformTeleportError, World, WorldTransform3D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::component::NavAgentError;

use crate::{NavMeshAgent3D, NavigationWorld3D};

impl NavMeshAgent3D {
    /// Teleport the agent of `entity` to the walkable point nearest to
    /// `position`, in world space. The node and its physics body move there
    /// without interpolation, and the agent's destination, path, speed and
    /// off-mesh link are cleared. Answers `false`, and changes nothing, when
    /// the agent type has no navmesh or no walkable point is near `position`.
    pub fn warp(world: &mut World, entity: Entity, position: Vector3) -> Result<bool, NavAgentError> {
        if !position.is_finite() {
            return Err(NavAgentError::NotFinite("position"));
        }
        let agent_type_id = world
            .get_component::<Self>(entity)
            .ok_or(NavAgentError::MissingAgent)?
            .agent_type_id;
        let pose = world
            .get_component::<Transform3D>(entity)
            .map_or_else(Transform3D::identity, |transform| *transform);
        let Some(pose) = warp_pose(world, entity, agent_type_id, pose, position) else {
            return Ok(false);
        };
        world.teleport_transform_3d(entity, pose).map_err(|error| match error {
            TransformTeleportError::EntityDead => NavAgentError::MissingAgent,
            TransformTeleportError::RenderSnapshotInUse => NavAgentError::WorldInUse,
        })?;
        if let Some(mut agent) = world.get_component_mut::<Self>(entity) {
            agent.stop_after_warp();
        }
        Ok(true)
    }

    /// Clear its destination, path, speed and off-mesh link.
    pub(crate) fn stop_after_warp(&mut self) {
        self.state.reset_motion();
        self.complete_off_mesh_link();
    }
}

/// `pose`, the local pose of `entity`, moved to the walkable point nearest to
/// `position`, or nothing when `agent_type_id` has no navmesh or no walkable
/// point near `position`.
pub(crate) fn warp_pose(
    world: &World,
    entity: Entity,
    agent_type_id: NavAgentTypeId,
    mut pose: Transform3D,
    position: Vector3,
) -> Option<Transform3D> {
    let point = world
        .get_resource::<NavigationWorld3D>()
        .and_then(|nav_world| nav_world.nearest_walkable(position, agent_type_id))?;
    let parent = world
        .get_component::<Parent>(entity)
        .and_then(|parent| world.get_component::<WorldTransform3D>(parent.0).map(|parent| *parent));
    match parent {
        Some(parent) => pose.set_world_position(&parent, point),
        None => pose.set_local_position(point),
    }
    Some(pose)
}

#[cfg(test)]
#[path = "tests/warp/mod.rs"]
mod tests;
