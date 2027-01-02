//! Runtime navigation world resource. Holds all loaded navmeshes keyed by
//! agent type, agent type definitions, and the area costs copied from the
//! shared [`NavAreaCosts`].

use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_core::{Entity, JobHandle, Vector3, WorkerPool};
use acacia_ecs::Resource;
use glam::Vec3;
use hashbrown::{HashMap, HashSet};

use crate::bake::carve::carve_nav_mesh;
use crate::bake::{BakeError3D, NavMeshBakeSettings3D, NavMeshBuilder3D, collect_world_into_builder, scene_builder};
use crate::nav_mesh::NavMesh3D;
use crate::obstacle::ObstacleVolume;
use crate::query::{NavMeshHit3D, NavMeshQuery3D, NavRaycastHit3D};
use crate::settings::NavigationSettings3D;
use crate::tiled::{mesh::TiledNavMesh, query::TiledNavMeshQuery};
use crate::{NavPath3D, pathfind};
use acacia_ecs::World;
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::MAX_AREAS;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::raycast::NavRaycastReason;
use acacia_navigation::rvo::{RvoAgentRegistry, RvoSimulation};
use acacia_navigation::settings::NavigationSettings;

/// The most threads one world finds paths on.
const MAX_PATH_WORKERS: usize = 4;

/// Holds all loaded navmeshes, keyed by agent type ID. Acts as the central
/// entry point for runtime navigation queries.
pub struct NavigationWorld3D {
    pub(crate) nav_meshes: HashMap<NavAgentTypeId, Arc<NavMesh3D>>,
    pub(crate) queries: HashMap<NavAgentTypeId, NavMeshQuery3D>,
    pub(crate) agent_types: Vec<AgentType>,
    /// Runtime carved navmesh variants (lazily created when obstacles move).
    pub(crate) carved_meshes: HashMap<NavAgentTypeId, Arc<NavMesh3D>>,
    /// Last-observed world-space position of each navigation obstacle entity.
    /// Populated by [`crate::systems::nav_mesh_obstacle_system_3d`] and consumed
    /// by the obstacle-carving branch.
    pub(crate) obstacle_last_positions: HashMap<Entity, Vec3>,
    /// Per-agent-type dirty bit set by the obstacle system when an obstacle
    /// has moved more than its `carve_move_threshold`. The carving branch
    /// will clear it after re-baking the carved navmesh variant.
    pub(crate) nav_mesh_dirty: HashMap<NavAgentTypeId, bool>,
    /// Per-agent-type monotonic generation counter. Bumped on every load,
    /// re-bake, recarve, or clear-carved. Agents compare their cached
    /// `path_generation` to this value and invalidate the path when it
    /// advances.
    pub(crate) nav_mesh_generations: HashMap<NavAgentTypeId, u32>,
    /// Monotonic counter per agent type bumped only by [`Self::load_nav_mesh`]
    /// and [`Self::unload_nav_mesh`] (never by runtime obstacle carving), so an
    /// in-flight async auto-bake can tell whether another caller replaced or
    /// unloaded the base mesh while the worker ran.
    pub(crate) base_mesh_generations: HashMap<NavAgentTypeId, u32>,
    /// Last copy of the shared [`NavAreaCosts`], applied to every loaded
    /// [`NavMeshQuery3D`] and to each query built later, so navmeshes that
    /// load after a sync inherit the costs.
    pub(crate) area_costs: NavAreaCosts,
    /// Per-agent-type tiled navmesh registry. Parallel to `nav_meshes`: when a
    /// tiled mesh is registered for an agent type, `find_path` routes through
    /// [`TiledNavMeshQuery`] rather than the single-mesh
    /// [`NavMeshQuery3D`]. The shared `Arc<TiledNavMesh>` mutates in place via
    /// interior locks, so any other holder of the same `Arc` (e.g. the
    /// scripting FFI handle registry) observes tile load/unload events
    /// without re-registration.
    pub(crate) tiled_nav_meshes: HashMap<NavAgentTypeId, Arc<TiledNavMesh>>,
    pub(crate) auto_baked: HashSet<NavAgentTypeId>,
    /// Where [`Self::find_path_async`] finds paths.
    path_workers: WorkerPool,
}

impl NavigationWorld3D {
    /// Construct an empty navigation world with built-in area definitions and
    /// the default humanoid agent type registered.
    pub(crate) fn new() -> Self {
        Self {
            nav_meshes: HashMap::new(),
            queries: HashMap::new(),
            agent_types: vec![AgentType::default()],
            carved_meshes: HashMap::new(),
            obstacle_last_positions: HashMap::new(),
            nav_mesh_dirty: HashMap::new(),
            nav_mesh_generations: HashMap::new(),
            base_mesh_generations: HashMap::new(),
            area_costs: NavAreaCosts::default(),
            tiled_nav_meshes: HashMap::new(),
            auto_baked: HashSet::new(),
            path_workers: WorkerPool::new("acacia-navigation3d-path", MAX_PATH_WORKERS),
        }
    }

    pub(crate) fn bake_scene(world: &mut World, agent_type_id: NavAgentTypeId) -> Result<(), BakeError3D> {
        let mut configured_agents = world
            .get_resource::<NavigationSettings>()
            .map(|config| config.agent_types.clone())
            .unwrap_or_default();
        if configured_agents.is_empty() {
            configured_agents.push(AgentType::default());
        }
        let agent = configured_agents
            .iter()
            .find(|candidate| candidate.id == agent_type_id)
            .cloned()
            .ok_or(BakeError3D::UnknownAgentType(agent_type_id.value()))?;
        let settings = world
            .get_resource::<NavigationSettings3D>()
            .map(|config| config.bake.to_bake_settings())
            .unwrap_or_default();
        let nav_mesh = scene_builder(world).bake(&agent, &settings)?;
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        let mut nav_world = world.resource_mut::<Self>();
        nav_world.set_agent_types(configured_agents);
        nav_world.sync_area_costs(&costs);
        nav_world.load_nav_mesh(agent_type_id, nav_mesh);
        Ok(())
    }

    pub(crate) fn set_agent_types(&mut self, agent_types: Vec<AgentType>) {
        if !agent_types.is_empty() {
            self.agent_types = agent_types;
        }
    }

    /// Copy the shared area costs into every loaded query, each agent type
    /// getting its own table. The copy is kept so navmeshes loaded later
    /// inherit the costs without waiting for the next sync.
    pub(crate) fn sync_area_costs(&mut self, costs: &NavAreaCosts) {
        self.area_costs = costs.clone();
        for (agent_type_id, query) in &mut self.queries {
            copy_area_costs(
                query,
                acacia_navigation::engine::area_costs_for_agent(&self.area_costs, *agent_type_id),
            );
        }
    }

    /// Current monotonic generation counter for the navmesh associated with
    /// `agent_type_id`. Bumped every time the underlying navmesh changes
    /// (load, re-bake, recarve, clear-carved). Agents compare their cached
    /// `path_generation` to this value and invalidate the path when it
    /// advances. Returns `0` if the agent type has no loaded navmesh.
    pub fn nav_mesh_generation(&self, agent_type_id: NavAgentTypeId) -> u32 {
        self.nav_mesh_generations.get(&agent_type_id).copied().unwrap_or(0)
    }

    /// Internal helper to bump the navmesh generation for `agent_type_id`.
    /// Saturates at `u32::MAX` to avoid wrapping back to 0 (which would
    /// alias the "no navmesh" sentinel).
    fn bump_generation(&mut self, agent_type_id: NavAgentTypeId) {
        let entry = self.nav_mesh_generations.entry(agent_type_id).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    pub(crate) fn base_mesh_generation(&self, agent_type_id: NavAgentTypeId) -> u32 {
        self.base_mesh_generations.get(&agent_type_id).copied().unwrap_or(0)
    }

    fn bump_base_generation(&mut self, agent_type_id: NavAgentTypeId) {
        let entry = self.base_mesh_generations.entry(agent_type_id).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    /// Mark every loaded navmesh variant as needing a re-carve. Used by the
    /// obstacle system whenever any tracked obstacle has moved more than its
    /// `carve_move_threshold` since the previous observation. The carving
    /// branch consumes this flag via [`Self::take_dirty_nav_meshes`].
    pub(crate) fn mark_all_nav_meshes_dirty(&mut self) {
        for agent_type_id in self.nav_meshes.keys().copied().collect::<Vec<_>>() {
            self.nav_mesh_dirty.insert(agent_type_id, true);
        }
    }

    /// Pull and clear the set of dirty agent type IDs. Intended to be called
    /// by the obstacle-carving branch after it has rebuilt the carved
    /// variants. Returns the agent type ids whose dirty flag was set.
    pub(crate) fn take_dirty_nav_meshes(&mut self) -> Vec<NavAgentTypeId> {
        let mut dirty = Vec::new();
        for (k, v) in self.nav_mesh_dirty.iter_mut() {
            if *v {
                dirty.push(*k);
                *v = false;
            }
        }
        dirty
    }

    /// Install a baked navmesh for the given agent type. Replaces any
    /// previous navmesh for that type, drops any carved variant, and
    /// constructs a fresh query engine. Bumps `nav_mesh_generation` so
    /// cached agent paths are invalidated. Applies the last synced area
    /// costs for the agent type so the new query inherits them.
    pub(crate) fn load_nav_mesh(&mut self, agent_type_id: NavAgentTypeId, nav_mesh: NavMesh3D) {
        let arc = Arc::new(nav_mesh);
        let mut query = NavMeshQuery3D::new(arc.clone());
        copy_area_costs(
            &mut query,
            acacia_navigation::engine::area_costs_for_agent(&self.area_costs, agent_type_id),
        );
        self.queries.insert(agent_type_id, query);
        self.nav_meshes.insert(agent_type_id, arc);
        self.carved_meshes.remove(&agent_type_id);
        self.auto_baked.remove(&agent_type_id);
        if !self.obstacle_last_positions.is_empty() {
            self.nav_mesh_dirty.insert(agent_type_id, true);
        }
        self.bump_base_generation(agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// Remove a navmesh and its query engine for the given agent type.
    pub(crate) fn unload_nav_mesh(&mut self, agent_type_id: NavAgentTypeId) {
        self.nav_meshes.remove(&agent_type_id);
        self.queries.remove(&agent_type_id);
        self.carved_meshes.remove(&agent_type_id);
        self.auto_baked.remove(&agent_type_id);
        self.nav_mesh_dirty.remove(&agent_type_id);
        self.bump_base_generation(agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// Borrow the query engine for the given agent type, if a navmesh has
    /// been loaded. When a carved variant exists for the agent type, the
    /// query is backed by the carved mesh; otherwise it is backed by the
    /// base mesh.
    pub(crate) fn query(&self, agent_type_id: NavAgentTypeId) -> Option<&NavMeshQuery3D> {
        self.queries.get(&agent_type_id)
    }

    /// Agent type ids whose navmesh is currently loaded. Used by the editor
    /// to populate the Navigation window's "Loaded navmeshes" list.
    pub fn loaded_agent_types(&self) -> Vec<NavAgentTypeId> {
        let mut agent_types: Vec<NavAgentTypeId> = self.nav_meshes.keys().copied().collect();
        agent_types.sort_unstable();
        agent_types
    }

    /// Bake-time statistics for the navmesh loaded for `agent_type_id`.
    /// Returns `None` when no navmesh is loaded. Used by the editor's
    /// Navigation window to show vertex / polygon counts and an estimated
    /// memory footprint. When a carved variant is installed, stats reflect
    /// the carved mesh so the displayed counts match what the runtime
    /// queries against.
    pub(crate) fn nav_mesh_stats(&self, agent_type_id: NavAgentTypeId) -> Option<crate::nav_mesh::NavMeshStats3D> {
        let query = self.queries.get(&agent_type_id)?;
        let mesh = query.nav_mesh();
        let vertex_count = mesh.vertices().len() as u32;
        let polygon_count = mesh.polygons().len() as u32;
        let off_mesh_link_count = mesh.off_mesh_links().len() as u32;
        // Sum the size of each backing vector. Detail mesh and off-mesh
        // links are included; `Arc` overhead and the BVH's internal heap
        // are excluded (the BVH's `Vec<NavBvhNode>` size is the dominant
        // contributor and we count it via its surface API).
        let vertex_bytes = std::mem::size_of_val(mesh.vertices()) as u64;
        let polygon_bytes = std::mem::size_of_val(mesh.polygons()) as u64;
        let area_bytes = mesh.area_ids().len() as u64;
        let detail_vertex_bytes = std::mem::size_of_val(mesh.detail_vertices()) as u64;
        let detail_triangle_bytes = std::mem::size_of_val(mesh.detail_triangles()) as u64;
        // OffMeshLink contains a String, so we use size_of plus an
        // average-tag overhead approximation. Counting just size_of is a
        // safe under-estimate; the editor uses this as a rough indicator.
        let off_mesh_bytes = std::mem::size_of_val(mesh.off_mesh_links()) as u64;
        let estimated_bytes =
            vertex_bytes + polygon_bytes + area_bytes + detail_vertex_bytes + detail_triangle_bytes + off_mesh_bytes;
        let (bmin, bmax) = mesh.bounds();
        Some(crate::nav_mesh::NavMeshStats3D {
            vertex_count,
            polygon_count,
            off_mesh_link_count,
            estimated_bytes,
            bounds_min: bmin,
            bounds_max: bmax,
        })
    }

    /// Re-carve the base navmesh for `agent_type_id` using the supplied
    /// 3D obstacle volumes. Each [`ObstacleVolume`] contains both a
    /// conservative XZ footprint (already expanded by `agent_radius`) and a
    /// world-space Y extent. The carve algorithm filters polygons by Y
    /// overlap before running the 2D SAT overlap test, so an obstacle on
    /// one floor of a multi-storey navmesh will not affect polygons on a
    /// different floor.
    ///
    /// Calling with an empty `obstacles` slice is equivalent to
    /// [`Self::clear_carved`].
    pub(crate) fn recarve(&mut self, agent_type_id: NavAgentTypeId, obstacles: &[ObstacleVolume]) {
        if obstacles.is_empty() {
            self.clear_carved(agent_type_id);
            return;
        }
        let base = match self.nav_meshes.get(&agent_type_id).cloned() {
            Some(arc) => arc,
            None => return,
        };
        let carved = carve_nav_mesh(&base, obstacles, 6);
        let arc = Arc::new(carved);
        let mut query = NavMeshQuery3D::new(arc.clone());
        copy_area_costs(
            &mut query,
            acacia_navigation::engine::area_costs_for_agent(&self.area_costs, agent_type_id),
        );
        self.queries.insert(agent_type_id, query);
        self.carved_meshes.insert(agent_type_id, arc);
        self.bump_generation(agent_type_id);
    }

    /// Drop the carved variant for `agent_type_id` and rebuild the query
    /// engine against the base navmesh. No-op when no carved variant
    /// exists.
    pub(crate) fn clear_carved(&mut self, agent_type_id: NavAgentTypeId) {
        if self.carved_meshes.remove(&agent_type_id).is_none() {
            return;
        }
        if let Some(base) = self.nav_meshes.get(&agent_type_id).cloned() {
            let mut query = NavMeshQuery3D::new(base);
            copy_area_costs(
                &mut query,
                acacia_navigation::engine::area_costs_for_agent(&self.area_costs, agent_type_id),
            );
            self.queries.insert(agent_type_id, query);
        } else {
            self.queries.remove(&agent_type_id);
        }
        self.bump_generation(agent_type_id);
    }

    /// Whether `agent_type_id` currently has a carved variant installed.
    pub(crate) fn is_carved(&self, agent_type_id: NavAgentTypeId) -> bool {
        self.carved_meshes.contains_key(&agent_type_id)
    }

    /// Register a tiled navmesh for the given agent type. When present,
    /// [`Self::find_path`] dispatches through [`TiledNavMeshQuery`] instead
    /// of the single-mesh [`NavMeshQuery3D`]. Returns the previously-registered
    /// tiled navmesh, if any. The supplied `Arc` is shared with the
    /// scripting FFI handle registry so tile load/unload events on either
    /// side are reflected here without re-registration.
    pub fn register_tiled_nav_mesh(
        &mut self,
        agent_type_id: NavAgentTypeId,
        mesh: Arc<TiledNavMesh>,
    ) -> Option<Arc<TiledNavMesh>> {
        self.tiled_nav_meshes.insert(agent_type_id, mesh)
    }

    /// Drop the tiled-navmesh registration for the given agent type, falling
    /// back to the single-mesh [`NavMeshQuery3D`] (if any) on subsequent
    /// queries. Returns the previously-registered tiled navmesh, if any.
    pub fn unregister_tiled_nav_mesh(&mut self, agent_type_id: NavAgentTypeId) -> Option<Arc<TiledNavMesh>> {
        self.tiled_nav_meshes.remove(&agent_type_id)
    }

    /// Borrow the tiled navmesh registered for the given agent type, if any.
    pub(crate) fn tiled_nav_mesh(&self, agent_type_id: NavAgentTypeId) -> Option<&Arc<TiledNavMesh>> {
        self.tiled_nav_meshes.get(&agent_type_id)
    }

    /// A query over `tiled` with the area costs of `agent_type_id`.
    fn tiled_query(&self, tiled: &Arc<TiledNavMesh>, agent_type_id: NavAgentTypeId) -> TiledNavMeshQuery {
        TiledNavMeshQuery::for_agent(tiled.clone(), &self.area_costs, agent_type_id)
    }

    /// The point nearest to `position` that an agent of `agent_type_id` can
    /// stand on, within reach of a path's end points.
    pub(crate) fn nearest_walkable(&self, position: Vector3, agent_type_id: NavAgentTypeId) -> Option<Vector3> {
        if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            return self.tiled_query(tiled, agent_type_id).nearest_walkable(position);
        }
        self.query(agent_type_id)?
            .nearest_walkable(position.to_glam())
            .map(ToScript::to_script)
    }

    /// Synchronous pathfinding through the query engine. When a tiled navmesh
    /// is registered for the requested agent type, the query is routed
    /// through [`TiledNavMeshQuery`]; otherwise the single-mesh
    /// [`NavMeshQuery3D`] is used.
    pub fn find_path(&self, start: Vector3, goal: Vector3, agent_type_id: NavAgentTypeId) -> NavPath3D {
        if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            return self.tiled_query(tiled, agent_type_id).find_path(start, goal);
        }
        match self.query(agent_type_id) {
            Some(query) => query.find_path(start.to_glam(), goal.to_glam()),
            None => NavPath3D::empty(),
        }
    }

    /// [`Self::find_path`] on one of the world's worker threads, over the
    /// same navmesh: the tiled one when one is registered for the agent type,
    /// otherwise a copy of the single mesh `Arc` and its area costs. The
    /// handle resolves at once to an empty path when neither is loaded, and
    /// to the path found here when no worker thread can start.
    pub fn find_path_async(&self, start: Vector3, goal: Vector3, agent_type_id: NavAgentTypeId) -> PathHandle3D {
        let job = if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            let query = self.tiled_query(tiled, agent_type_id);
            self.path_workers.spawn(move || query.find_path(start, goal))
        } else if let Some(query) = self.query(agent_type_id) {
            let nav_mesh = query.nav_mesh().clone();
            let area_costs = query.area_costs_snapshot();
            self.path_workers
                .spawn(move || compute_path(&nav_mesh, &area_costs, start.to_glam(), goal.to_glam()))
        } else {
            return PathHandle3D::ready(NavPath3D::empty());
        };
        match job {
            Some(job) => PathHandle3D::pending(job),
            None => PathHandle3D::ready(self.find_path(start, goal, agent_type_id)),
        }
    }

    /// Find the nearest point on the navmesh to `pos` for the given agent
    /// type, on the tiled one when one is registered.
    pub fn sample_position(
        &self,
        pos: Vector3,
        max_distance: f32,
        agent_type_id: NavAgentTypeId,
    ) -> Option<NavMeshHit3D> {
        if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            return self
                .tiled_query(tiled, agent_type_id)
                .sample_position(pos, max_distance);
        }
        self.query(agent_type_id)
            .and_then(|q| q.sample_position(pos.to_glam(), max_distance))
    }

    /// Trace a segment from `start` to `end` over the navmesh of
    /// `agent_type_id`, the tiled one when one is registered. `None` means the
    /// whole segment is walkable. A hit says where the segment stopped and why:
    /// at an edge of the navmesh, or at its start because that is off the
    /// navmesh or no navmesh is loaded.
    pub fn raycast(&self, start: Vector3, end: Vector3, agent_type_id: NavAgentTypeId) -> Option<NavRaycastHit3D> {
        if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            return self.tiled_query(tiled, agent_type_id).raycast(start, end);
        }
        match self.query(agent_type_id) {
            Some(query) => query.raycast(start.to_glam(), end.to_glam()),
            None => Some(NavRaycastHit3D::at_start(start, NavRaycastReason::NoNavMesh)),
        }
    }

    /// Whether `goal` is reachable from `start` for the given agent type, over
    /// the tiled navmesh when one is registered.
    pub fn is_reachable(&self, start: Vector3, goal: Vector3, agent_type_id: NavAgentTypeId) -> bool {
        if let Some(tiled) = self.tiled_nav_meshes.get(&agent_type_id) {
            return self.tiled_query(tiled, agent_type_id).is_reachable(start, goal);
        }
        match self.query(agent_type_id) {
            Some(query) => query.is_reachable(start.to_glam(), goal.to_glam()),
            None => false,
        }
    }

    /// Registered agent types.
    pub(crate) fn agent_types(&self) -> &[AgentType] {
        &self.agent_types
    }

    /// Bake one navmesh per agent type defined in `config` from `builder` and
    /// install each result. Returns the per-type bake results in input
    /// order; navmeshes that bake successfully are loaded via
    /// [`Self::load_nav_mesh`]. Failed bakes leave the existing navmesh (if
    /// any) untouched.
    pub(crate) fn bake_all_from_config(
        &mut self,
        builder: &crate::bake::NavMeshBuilder3D,
        config: &acacia_navigation::settings::NavigationSettings,
        settings: &crate::bake::NavMeshBakeSettings3D,
    ) -> Vec<(NavAgentTypeId, Result<(), crate::bake::BakeError3D>)> {
        let agent_types: Vec<AgentType> = if config.agent_types.is_empty() {
            // Empty list means "bake for every type already known to the
            // navigation world", which makes the common one-type project
            // configurable with zero TOML.
            self.agent_types.clone()
        } else {
            self.agent_types = config.agent_types.clone();
            config.agent_types.clone()
        };
        let bake_results = builder.bake_for_agent_types(&agent_types, settings);
        let mut out: Vec<(NavAgentTypeId, Result<(), crate::bake::BakeError3D>)> =
            Vec::with_capacity(bake_results.len());
        for (id, result) in bake_results {
            match result {
                Ok(mesh) => {
                    self.load_nav_mesh(id, mesh);
                    out.push((id, Ok(())));
                }
                Err(e) => out.push((id, Err(e))),
            }
        }
        out
    }
}

impl Resource for NavigationWorld3D {}

/// The 3D world's local avoidance: its RVO simulation and the agents the 3D
/// agent system keeps in it.
#[derive(Default)]
pub struct Avoidance3D {
    pub simulation: RvoSimulation,
    pub registry: RvoAgentRegistry,
}

impl Resource for Avoidance3D {}

/// Write one agent type's area cost table into a query.
fn copy_area_costs(query: &mut NavMeshQuery3D, costs: &[f32; MAX_AREAS]) {
    for (area, cost) in (0..=u8::MAX).zip(costs) {
        query.set_area_cost(area, *cost);
    }
}

/// Standalone path computation used by [`NavigationWorld3D::find_path_async`].
/// Mirrors the body of [`NavMeshQuery3D::find_path`] but operates on the
/// cloned navmesh `Arc` so the background thread does not need to borrow the
/// query.
fn compute_path(nav_mesh: &Arc<NavMesh3D>, area_costs: &[f32; MAX_AREAS], start: Vec3, goal: Vec3) -> NavPath3D {
    let query = NavMeshQuery3D::new(nav_mesh.clone());
    let extents = crate::query::default_extents();
    let (start_poly, start_proj) = match query.find_nearest_poly(start, extents) {
        Some(hit) => hit,
        None => return NavPath3D::empty(),
    };
    let (goal_poly, goal_proj) = match query.find_nearest_poly(goal, extents) {
        Some(hit) => hit,
        None => return NavPath3D::empty(),
    };
    pathfind::find_path(nav_mesh, area_costs, start_poly, start_proj, goal_poly, goal_proj)
}

/// Handle returned by [`NavigationWorld3D::find_path_async`]. Polled for
/// completion and consumed via [`Self::try_take`].
pub struct PathHandle3D {
    state: PathHandleState,
}

enum PathHandleState {
    Ready(Option<NavPath3D>),
    Pending(JobHandle<NavPath3D>),
}

impl PathHandle3D {
    /// Construct a handle whose result is already available.
    pub(crate) fn ready(path: NavPath3D) -> Self {
        Self {
            state: PathHandleState::Ready(Some(path)),
        }
    }

    /// Construct a handle for a path a worker is finding.
    fn pending(job: JobHandle<NavPath3D>) -> Self {
        Self {
            state: PathHandleState::Pending(job),
        }
    }

    /// Whether the result is ready to be taken, without blocking.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            PathHandleState::Ready(Some(_)) => true,
            PathHandleState::Ready(None) => false,
            PathHandleState::Pending(job) => job.is_finished(),
        }
    }

    /// Take the result if it is ready. Returns `None` when the handle is
    /// still pending or has already been consumed. A search that panicked
    /// yields an empty path, so callers do not stall forever.
    pub fn try_take(&mut self) -> Option<NavPath3D> {
        if !self.is_complete() {
            return None;
        }
        match std::mem::replace(&mut self.state, PathHandleState::Ready(None)) {
            PathHandleState::Ready(path) => path,
            PathHandleState::Pending(job) => Some(job.wait().unwrap_or_else(|_| NavPath3D::empty())),
        }
    }
}

/// Collect ECS-authored navigation surfaces, static obstacles, off-mesh links
/// and 3D area modifiers, then bake all configured agent types into the shared
/// navigation world.
pub fn bake_all_from_world(
    nav_world: &mut NavigationWorld3D,
    world: &World,
    builder: &mut NavMeshBuilder3D,
    config: &NavigationSettings,
    settings: &NavMeshBakeSettings3D,
) -> Vec<(NavAgentTypeId, Result<(), BakeError3D>)> {
    collect_world_into_builder(world, builder);
    nav_world.bake_all_from_config(builder, config, settings)
}

#[cfg(test)]
#[path = "tests/resources/mod.rs"]
mod tests;
