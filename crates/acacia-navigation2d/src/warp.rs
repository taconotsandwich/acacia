//! Teleporting a 2D agent onto its navmesh.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use acacia_ecs::{Parent, Transform2D, TransformTeleportError, World, WorldTransform2D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::component::NavAgentError;

use crate::{NavMeshAgent2D, NavigationWorld2D};

impl NavMeshAgent2D {
    /// Teleport the agent of `entity` to the walkable point nearest to
    /// `position`, in world space. The node and its physics body move there
    /// without interpolation, and the agent's destination, path and speed are
    /// cleared. Answers `false`, and changes nothing, when the agent type has
    /// no navmesh or no walkable point is near `position`.
    pub fn warp(world: &mut World, entity: Entity, position: Vector2) -> Result<bool, NavAgentError> {
        if !position.is_finite() {
            return Err(NavAgentError::NotFinite("position"));
        }
        let agent_type_id = world
            .get_component::<Self>(entity)
            .ok_or(NavAgentError::MissingAgent)?
            .agent_type_id;
        let pose = world
            .get_component::<Transform2D>(entity)
            .map_or_else(Transform2D::identity, |transform| *transform);
        let Some(pose) = warp_pose(world, entity, agent_type_id, pose, position) else {
            return Ok(false);
        };
        world.teleport_transform_2d(entity, pose).map_err(|error| match error {
            TransformTeleportError::EntityDead => NavAgentError::MissingAgent,
            TransformTeleportError::RenderSnapshotInUse => NavAgentError::WorldInUse,
        })?;
        if let Some(mut agent) = world.get_component_mut::<Self>(entity) {
            agent.stop_after_warp();
        }
        Ok(true)
    }

    /// Clear its destination, path and speed.
    pub(crate) fn stop_after_warp(&mut self) {
        self.state.reset_motion();
    }
}

/// `pose`, the local pose of `entity`, moved to the walkable point nearest to
/// `position`, or nothing when `agent_type_id` has no navmesh or no walkable
/// point near `position`.
pub(crate) fn warp_pose(
    world: &World,
    entity: Entity,
    agent_type_id: NavAgentTypeId,
    mut pose: Transform2D,
    position: Vector2,
) -> Option<Transform2D> {
    let point = world
        .get_resource::<NavigationWorld2D>()
        .and_then(|nav_world| nav_world.query(agent_type_id)?.nearest_walkable(position.to_glam()))?
        .to_script();
    let parent = world
        .get_component::<Parent>(entity)
        .and_then(|parent| world.get_component::<WorldTransform2D>(parent.0).map(|parent| *parent));
    match parent {
        Some(parent) => pose.set_world_position(&parent, point),
        None => pose.set_local_position(point),
    }
    Some(pose)
}

#[cfg(test)]
#[path = "tests/warp/mod.rs"]
mod tests;
