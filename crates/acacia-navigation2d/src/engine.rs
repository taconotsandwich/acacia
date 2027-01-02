//! Engine-internal APIs for 2D navigation worlds and navmesh builders.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area_costs::NavAreaCosts;
use glam::{Affine2, Vec2};

use crate::NavMeshAgent2D;
use crate::bake::{BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D};
use crate::nav_mesh::{NavMesh2D, NavMeshStats2D};
use crate::query::NavMeshQuery2D;
use crate::source::NavMeshSource2D;
use crate::world::NavigationWorld2D;

/// An empty navigation world: no navmesh loaded and the built-in area costs.
pub fn navigation_world_2d() -> NavigationWorld2D {
    NavigationWorld2D::new()
}

pub fn bake_scene(world: &mut World, agent_type_id: NavAgentTypeId) -> Result<(), BakeError2D> {
    NavigationWorld2D::bake_scene(world, agent_type_id)
}

pub fn load_nav_mesh(world: &mut NavigationWorld2D, agent_type_id: NavAgentTypeId, nav_mesh: NavMesh2D) {
    world.load_nav_mesh(agent_type_id, nav_mesh);
}

pub fn unload_nav_mesh(world: &mut NavigationWorld2D, agent_type_id: NavAgentTypeId) {
    world.unload_nav_mesh(agent_type_id);
}

pub fn sync_area_costs(world: &mut NavigationWorld2D, costs: &NavAreaCosts) {
    world.sync_area_costs(costs);
}

pub fn recarve(world: &mut NavigationWorld2D, agent_type_id: NavAgentTypeId, footprints: &[Vec<Vec2>]) {
    world.recarve(agent_type_id, footprints);
}

pub fn clear_carved(world: &mut NavigationWorld2D, agent_type_id: NavAgentTypeId) {
    world.clear_carved(agent_type_id);
}

pub fn query(world: &NavigationWorld2D, agent_type_id: NavAgentTypeId) -> Option<&NavMeshQuery2D> {
    world.query(agent_type_id)
}

pub fn nav_mesh_stats(world: &NavigationWorld2D, agent_type_id: NavAgentTypeId) -> Option<NavMeshStats2D> {
    world.nav_mesh_stats(agent_type_id)
}

pub fn builder_add_source(builder: &mut NavMeshBuilder2D, source: &NavMeshSource2D, transform: Affine2) {
    builder.add_source(source, transform);
}

pub fn builder_add_sources(builder: &mut NavMeshBuilder2D, world: &World, root: Entity) {
    builder.add_sources(world, root);
}

pub fn builder_bake(
    builder: &NavMeshBuilder2D,
    agent_type: &AgentType,
    settings: &NavMeshBakeSettings2D,
) -> Result<NavMesh2D, BakeError2D> {
    builder.bake(agent_type, settings)
}

/// `pose`, the local pose of `entity`, moved to the walkable point nearest to
/// `position`, or nothing when `agent_type_id` has no navmesh or no walkable
/// point near `position`.
pub fn warp_pose(
    world: &World,
    entity: Entity,
    agent_type_id: NavAgentTypeId,
    pose: acacia_ecs::Transform2D,
    position: acacia_core::Vector2,
) -> Option<acacia_ecs::Transform2D> {
    crate::warp::warp_pose(world, entity, agent_type_id, pose, position)
}

/// Stop an agent that a warp moved.
pub fn stop_after_warp(agent: &mut NavMeshAgent2D) {
    agent.stop_after_warp();
}

/// The place of `error` in C# `BakeError2D`.
pub const fn bake_error_code(error: &BakeError2D) -> u8 {
    match error {
        BakeError2D::NoWalkableArea => 0,
        BakeError2D::InvalidPolygon { .. } => 1,
        BakeError2D::InvalidSettings(_) => 2,
        BakeError2D::UnknownAgentType(_) => 3,
    }
}
