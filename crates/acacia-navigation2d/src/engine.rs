//! Engine-internal APIs for 2D navigation worlds and navmesh builders.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area_costs::NavAreaCosts;
use glam::{Affine2, Vec2};

use crate::bake::{BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D};
use crate::nav_mesh::{NavMesh2D, NavMeshStats2D};
use crate::query::{NavMeshQuery2D, NavMeshRaycastResult2D};
use crate::source::NavMeshSource;
use crate::world::{NavigationWorld2D, PathHandle2D};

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

pub fn raycast(
    world: &NavigationWorld2D,
    start: Vec2,
    end: Vec2,
    agent_type_id: NavAgentTypeId,
) -> Option<NavMeshRaycastResult2D> {
    world.raycast(start, end, agent_type_id)
}

pub fn find_path_async(
    world: &NavigationWorld2D,
    start: Vec2,
    goal: Vec2,
    agent_type_id: NavAgentTypeId,
) -> PathHandle2D {
    world.find_path_async(start, goal, agent_type_id)
}

pub fn nav_mesh_stats(world: &NavigationWorld2D, agent_type_id: NavAgentTypeId) -> Option<NavMeshStats2D> {
    world.nav_mesh_stats(agent_type_id)
}

pub fn builder_add_source(builder: &mut NavMeshBuilder2D, source: &NavMeshSource, transform: Affine2) {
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
