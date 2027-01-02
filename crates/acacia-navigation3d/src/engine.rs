//! Engine-internal APIs for 3D navigation worlds, builders, and tiled meshes.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::settings::NavigationSettings;
use glam::Affine3A;

use crate::NavMeshAgent3D;
use crate::bake::{
    BakeError3D, BakeHandle, BakeProgressCallback, NavMeshBakeSettings3D, NavMeshBuilder3D, TiledBakeOutput,
};
use crate::nav_mesh::{NavMesh3D, NavMeshStats3D};
use crate::obstacle::ObstacleVolume;
use crate::query::NavMeshQuery3D;
use crate::resources::NavigationWorld3D;
use crate::source::NavMeshSource3D;
use crate::systems::{
    CHECK_EMPTY_NAV_SURFACES_3D_SET as CHECK_EMPTY_SURFACES_SET, auto_bake_is_pending as is_auto_bake_pending,
    set_pending_nav_surfaces_3d as update_pending_nav_surfaces_3d,
};
use crate::tiled::TileCoord;
use crate::tiled::format::{NavMeshTile, TilePortal};
use crate::tiled::mesh::TiledNavMesh;
use crate::tiled_streaming::{StreamingTickResult, TileSource, TileStreamingPolicy};

/// The `PreRender` set that warns once per active [`crate::NavMeshSurface3D`]
/// that settles with no navigation source geometry.
pub const CHECK_EMPTY_NAV_SURFACES_3D_SET: &str = CHECK_EMPTY_SURFACES_SET;

/// An empty navigation world: no navmesh loaded, the built-in area costs and
/// the default agent type.
pub fn navigation_world_3d() -> NavigationWorld3D {
    NavigationWorld3D::new()
}

pub fn bake_scene(world: &mut World, agent_type_id: NavAgentTypeId) -> Result<(), BakeError3D> {
    NavigationWorld3D::bake_scene(world, agent_type_id)
}

/// Returns `true` while an automatic 3D navmesh bake is queued, in flight,
/// or waiting for a moving navigation source, static obstacle, or area
/// modifier to rest. Stays `true` while a navigation object keeps moving, so
/// callers must not wait on it in a scene with a permanent mover.
pub fn auto_bake_is_pending(world: &World) -> bool {
    is_auto_bake_pending(world)
}

/// Returns the active [`crate::NavMeshSurface3D`] entity that owns `entity`
/// (either `entity` itself, or its nearest active ancestor whose
/// `collect_children` is enabled).
pub fn owning_nav_surface_3d(world: &World, entity: Entity) -> Option<Entity> {
    let (owner, surface) = crate::bake::owning_surface(world, entity)?;
    (owner == entity || surface.collect_children).then_some(owner)
}

/// Records the active [`crate::NavMeshSurface3D`] entities whose geometry for
/// `provider` is still loading, suppressing empty-surface warnings until
/// those assets finish loading.
pub fn set_pending_nav_surfaces_3d(world: &mut World, provider: &'static str, pending: BTreeSet<Entity>) {
    update_pending_nav_surfaces_3d(world, provider, pending);
}

pub fn builder_add_source(builder: &mut NavMeshBuilder3D, source: &NavMeshSource3D, transform: Affine3A) {
    builder.add_source(source, transform);
}

pub fn builder_add_sources(builder: &mut NavMeshBuilder3D, world: &World, root: Entity) {
    builder.add_sources(world, root);
}

pub fn sync_area_costs(world: &mut NavigationWorld3D, costs: &NavAreaCosts) {
    world.sync_area_costs(costs);
}

pub fn load_nav_mesh(world: &mut NavigationWorld3D, agent_type_id: NavAgentTypeId, nav_mesh: NavMesh3D) {
    world.load_nav_mesh(agent_type_id, nav_mesh);
}

pub fn unload_nav_mesh(world: &mut NavigationWorld3D, agent_type_id: NavAgentTypeId) {
    world.unload_nav_mesh(agent_type_id);
}

pub fn query(world: &NavigationWorld3D, agent_type_id: NavAgentTypeId) -> Option<&NavMeshQuery3D> {
    world.query(agent_type_id)
}

pub fn nav_mesh_stats(world: &NavigationWorld3D, agent_type_id: NavAgentTypeId) -> Option<NavMeshStats3D> {
    world.nav_mesh_stats(agent_type_id)
}

pub fn recarve(world: &mut NavigationWorld3D, agent_type_id: NavAgentTypeId, obstacles: &[ObstacleVolume]) {
    world.recarve(agent_type_id, obstacles);
}

pub fn clear_carved(world: &mut NavigationWorld3D, agent_type_id: NavAgentTypeId) {
    world.clear_carved(agent_type_id);
}

pub fn is_carved(world: &NavigationWorld3D, agent_type_id: NavAgentTypeId) -> bool {
    world.is_carved(agent_type_id)
}

pub fn tiled_nav_mesh(world: &NavigationWorld3D, agent_type_id: NavAgentTypeId) -> Option<&Arc<TiledNavMesh>> {
    world.tiled_nav_mesh(agent_type_id)
}

pub fn agent_types(world: &NavigationWorld3D) -> &[AgentType] {
    world.agent_types()
}

pub fn bake_all_from_config(
    world: &mut NavigationWorld3D,
    builder: &NavMeshBuilder3D,
    config: &NavigationSettings,
    settings: &NavMeshBakeSettings3D,
) -> Vec<(NavAgentTypeId, Result<(), BakeError3D>)> {
    world.bake_all_from_config(builder, config, settings)
}

pub fn builder_add_off_mesh_links_from_world(builder: &mut NavMeshBuilder3D, world: &World) {
    builder.add_off_mesh_links_from_world(world);
}

pub fn builder_with_progress_callback(builder: NavMeshBuilder3D, callback: BakeProgressCallback) -> NavMeshBuilder3D {
    builder.with_progress_callback(callback)
}

pub fn builder_bake(
    builder: &NavMeshBuilder3D,
    agent_type: &AgentType,
    settings: &NavMeshBakeSettings3D,
) -> Result<NavMesh3D, BakeError3D> {
    builder.bake(agent_type, settings)
}

pub fn builder_bake_for_agent_types(
    builder: &NavMeshBuilder3D,
    agent_types: &[AgentType],
    settings: &NavMeshBakeSettings3D,
) -> Vec<(NavAgentTypeId, Result<NavMesh3D, BakeError3D>)> {
    builder.bake_for_agent_types(agent_types, settings)
}

pub fn builder_bake_tiled(
    builder: &NavMeshBuilder3D,
    tile_size: f32,
    agent_type: &AgentType,
    settings: &NavMeshBakeSettings3D,
) -> Result<TiledBakeOutput, BakeError3D> {
    builder.bake_tiled(tile_size, agent_type, settings)
}

pub fn builder_bake_async(
    builder: &NavMeshBuilder3D,
    agent_type: &AgentType,
    settings: &NavMeshBakeSettings3D,
) -> BakeHandle {
    builder.bake_async(agent_type, settings)
}

pub fn tile_mesh(tile: &NavMeshTile) -> &NavMesh3D {
    tile.mesh()
}

pub fn tile_portals(tile: &NavMeshTile) -> &[TilePortal] {
    tile.portals()
}

pub fn tile_from_nav_mesh(source: &NavMesh3D, coord: TileCoord, tile_size: f32) -> NavMeshTile {
    NavMeshTile::from_nav_mesh(source, coord, tile_size)
}

pub fn tiled_set_streaming_source(tiled: &TiledNavMesh, source: Arc<dyn TileSource>) {
    tiled.set_streaming_source(source);
}

pub fn tiled_set_streaming_policy(tiled: &TiledNavMesh, policy: TileStreamingPolicy) {
    tiled.set_streaming_policy(policy);
}

pub fn tiled_tick_streaming(tiled: &TiledNavMesh, runtime: &tokio::runtime::Handle) -> StreamingTickResult {
    tiled.tick_streaming(runtime)
}

/// `pose`, the local pose of `entity`, moved to the walkable point nearest to
/// `position`, or nothing when `agent_type_id` has no navmesh or no walkable
/// point near `position`.
pub fn warp_pose(
    world: &World,
    entity: Entity,
    agent_type_id: NavAgentTypeId,
    pose: acacia_ecs::Transform3D,
    position: acacia_core::Vector3,
) -> Option<acacia_ecs::Transform3D> {
    crate::warp::warp_pose(world, entity, agent_type_id, pose, position)
}

/// Clear the destination, path and speed of an agent that a warp moved.
pub fn stop_after_warp(agent: &mut NavMeshAgent3D) {
    agent.stop_after_warp();
}

/// The place of `error` in C# `BakeError3D`.
pub const fn bake_error_code(error: &crate::bake::BakeError3D) -> u8 {
    use crate::bake::BakeError3D;
    match error {
        BakeError3D::NoGeometry => 0,
        BakeError3D::DegenerateInput(_) => 1,
        BakeError3D::InvalidSettings { .. } => 2,
        BakeError3D::UnknownAgentType(_) => 3,
        BakeError3D::InternalError(_) => 4,
    }
}
