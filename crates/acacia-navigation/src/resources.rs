//! Runtime navigation world resource. Holds all loaded navmeshes keyed by
//! agent type, the shared RVO simulation, agent type definitions, and area
//! cost overrides.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::{Vec2, Vec3};
use hashbrown::HashMap;

use crate::agent_type::AgentType;
use crate::area::{NavMeshArea, MAX_AREAS};
use crate::bake::carve::carve_navmesh;
use crate::navmesh::NavMesh;
use crate::obstacle::ObstacleVolume;
use crate::path::NavPath;
use crate::pathfind;
use crate::query::{NavMeshHit, NavMeshQuery};
use crate::rvo::RvoSimulation;
use crate::tiled::{TiledNavMesh, TiledNavMeshQuery};

/// Holds all loaded navmeshes, keyed by agent type ID. Acts as the central
/// entry point for runtime navigation queries.
pub struct NavigationWorld {
    pub(crate) navmeshes: HashMap<u32, Arc<NavMesh>>,
    pub(crate) queries: HashMap<u32, NavMeshQuery>,
    pub(crate) rvo: RvoSimulation,
    pub(crate) agent_types: Vec<AgentType>,
    pub(crate) area_definitions: Vec<NavMeshArea>,
    /// Runtime carved navmesh variants (lazily created when obstacles move).
    pub(crate) carved_meshes: HashMap<u32, Arc<NavMesh>>,
    /// Last-observed world-space position of each `NavMeshObstacle` entity.
    /// Populated by [`crate::systems::nav_mesh_obstacle_system`] and consumed
    /// by the obstacle-carving branch.
    pub(crate) obstacle_last_positions: HashMap<Entity, Vec3>,
    /// Per-agent-type dirty bit set by the obstacle system when an obstacle
    /// has moved more than its `carve_move_threshold`. The carving branch
    /// will clear it after re-baking the carved navmesh variant.
    pub(crate) navmesh_dirty: HashMap<u32, bool>,
    /// Per-agent-type monotonic generation counter. Bumped on every load,
    /// re-bake, recarve, or clear-carved. Agents compare their cached
    /// `path_generation` to this value and invalidate the path when it
    /// advances.
    pub(crate) navmesh_generations: HashMap<u32, u32>,
    /// Per-area-index cost overrides applied to every loaded
    /// [`NavMeshQuery`]. Populated from [`crate::config::NavigationConfig`]
    /// at startup and re-applied when navmeshes load.
    pub(crate) configured_area_costs: HashMap<u8, f32>,
    /// Per-agent-type tiled navmesh registry. Parallel to `navmeshes`: when a
    /// tiled mesh is registered for an agent type, `find_path` routes through
    /// [`TiledNavMeshQuery`] rather than the single-mesh
    /// [`NavMeshQuery`]. The shared `Arc<TiledNavMesh>` mutates in place via
    /// interior locks, so any other holder of the same `Arc` (e.g. the
    /// scripting FFI handle registry) observes tile load/unload events
    /// without re-registration.
    pub(crate) tiled_navmeshes: HashMap<u32, Arc<TiledNavMesh>>,
}

impl NavigationWorld {
    /// Construct an empty navigation world with built-in area definitions and
    /// the default humanoid agent type registered.
    pub fn new() -> Self {
        Self {
            navmeshes: HashMap::new(),
            queries: HashMap::new(),
            rvo: RvoSimulation::new(),
            agent_types: vec![AgentType::default()],
            area_definitions: NavMeshArea::built_in().to_vec(),
            carved_meshes: HashMap::new(),
            obstacle_last_positions: HashMap::new(),
            navmesh_dirty: HashMap::new(),
            navmesh_generations: HashMap::new(),
            configured_area_costs: HashMap::new(),
            tiled_navmeshes: HashMap::new(),
        }
    }

    /// Apply per-area traversal cost overrides from a
    /// [`crate::config::NavigationConfig`]. Costs are remembered on the
    /// navigation world so freshly-loaded navmeshes inherit them too.
    pub fn apply_area_costs(&mut self, config: &crate::config::NavigationConfig) {
        for area in &config.areas {
            self.configured_area_costs.insert(area.index, area.cost);
        }
        let costs: Vec<(u8, f32)> = self
            .configured_area_costs
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        for query in self.queries.values_mut() {
            for (idx, cost) in &costs {
                query.set_area_cost(*idx, *cost);
            }
        }
    }

    /// Apply previously-configured per-area traversal costs to a single
    /// query. Called by [`Self::load_navmesh`] so freshly-loaded navmeshes
    /// inherit project costs without an extra startup tick.
    fn apply_configured_costs_to(&self, query: &mut NavMeshQuery) {
        for (idx, cost) in &self.configured_area_costs {
            query.set_area_cost(*idx, *cost);
        }
    }

    /// Current monotonic generation counter for the navmesh associated with
    /// `agent_type_id`. Bumped every time the underlying navmesh changes
    /// (load, re-bake, recarve, clear-carved). Agents compare their cached
    /// `path_generation` to this value and invalidate the path when it
    /// advances. Returns `0` if the agent type has no loaded navmesh.
    pub fn navmesh_generation(&self, agent_type_id: u32) -> u32 {
        self.navmesh_generations
            .get(&agent_type_id)
            .copied()
            .unwrap_or(0)
    }

    /// Internal helper to bump the navmesh generation for `agent_type_id`.
    /// Saturates at `u32::MAX` to avoid wrapping back to 0 (which would
    /// alias the "no navmesh" sentinel).
    fn bump_generation(&mut self, agent_type_id: u32) {
        let entry = self.navmesh_generations.entry(agent_type_id).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    /// Mark every loaded navmesh variant as needing a re-carve. Used by the
    /// obstacle system whenever any tracked obstacle has moved more than its
    /// `carve_move_threshold` since the previous observation. The carving
    /// branch consumes this flag via [`Self::take_dirty_navmeshes`].
    pub fn mark_all_navmeshes_dirty(&mut self) {
        for agent_type_id in self.navmeshes.keys().copied().collect::<Vec<_>>() {
            self.navmesh_dirty.insert(agent_type_id, true);
        }
    }

    /// Whether any loaded navmesh variant is currently flagged for re-carving.
    pub fn any_navmesh_dirty(&self) -> bool {
        self.navmesh_dirty.values().any(|d| *d)
    }

    /// Pull and clear the set of dirty agent type IDs. Intended to be called
    /// by the obstacle-carving branch after it has rebuilt the carved
    /// variants. Returns the agent type ids whose dirty flag was set.
    pub fn take_dirty_navmeshes(&mut self) -> Vec<u32> {
        let mut dirty = Vec::new();
        for (k, v) in self.navmesh_dirty.iter_mut() {
            if *v {
                dirty.push(*k);
                *v = false;
            }
        }
        dirty
    }

    /// Read-only view of the per-entity last-observed obstacle positions
    /// tracked by [`crate::systems::nav_mesh_obstacle_system`].
    pub fn obstacle_last_positions(&self) -> &HashMap<Entity, Vec3> {
        &self.obstacle_last_positions
    }

    /// Install a baked navmesh for the given agent type. Replaces any
    /// previous navmesh for that type, drops any carved variant, and
    /// constructs a fresh query engine. Bumps `navmesh_generation` so
    /// cached agent paths are invalidated. Applies any previously-configured
    /// per-area traversal costs so the new query inherits them.
    pub fn load_navmesh(&mut self, agent_type_id: u32, navmesh: NavMesh) {
        let arc = Arc::new(navmesh);
        let mut query = NavMeshQuery::new(arc.clone());
        self.apply_configured_costs_to(&mut query);
        self.queries.insert(agent_type_id, query);
        self.navmeshes.insert(agent_type_id, arc);
        self.carved_meshes.remove(&agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// Remove a navmesh and its query engine for the given agent type.
    pub fn unload_navmesh(&mut self, agent_type_id: u32) {
        self.navmeshes.remove(&agent_type_id);
        self.queries.remove(&agent_type_id);
        self.carved_meshes.remove(&agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// Borrow the query engine for the given agent type, if a navmesh has
    /// been loaded. When a carved variant exists for the agent type, the
    /// query is backed by the carved mesh; otherwise it is backed by the
    /// base mesh.
    pub fn get_query(&self, agent_type_id: u32) -> Option<&NavMeshQuery> {
        self.queries.get(&agent_type_id)
    }

    /// Agent type ids whose navmesh is currently loaded. Used by the editor
    /// to populate the Navigation window's "Loaded navmeshes" list. Order is
    /// unspecified -- callers that need a stable order must sort the result.
    pub fn loaded_agent_types(&self) -> Vec<u32> {
        self.navmeshes.keys().copied().collect()
    }

    /// Bake-time statistics for the navmesh loaded for `agent_type_id`.
    /// Returns `None` when no navmesh is loaded. Used by the editor's
    /// Navigation window to show vertex / polygon counts and an estimated
    /// memory footprint. When a carved variant is installed, stats reflect
    /// the carved mesh so the displayed counts match what the runtime
    /// queries against.
    pub fn navmesh_stats(&self, agent_type_id: u32) -> Option<crate::debug::NavMeshStats> {
        let query = self.queries.get(&agent_type_id)?;
        let mesh = query.navmesh();
        let vertex_count = mesh.vertices().len() as u32;
        let polygon_count = mesh.polygons().len() as u32;
        let off_mesh_link_count = mesh.off_mesh_links().len() as u32;
        // Sum the size of each backing vector. Detail mesh and off-mesh
        // links are included; `Arc` overhead and the BVH's internal heap
        // are excluded (the BVH's `Vec<NavBvhNode>` size is the dominant
        // contributor and we count it via its surface API).
        let vertex_bytes = (mesh.vertices().len() * std::mem::size_of::<Vec3>()) as u64;
        let polygon_bytes =
            (mesh.polygons().len() * std::mem::size_of::<crate::navmesh::NavMeshPolygon>()) as u64;
        let area_bytes = mesh.area_ids().len() as u64;
        let detail_vertex_bytes =
            (mesh.detail_vertices().len() * std::mem::size_of::<Vec3>()) as u64;
        let detail_triangle_bytes =
            (mesh.detail_triangles().len() * std::mem::size_of::<[u8; 4]>()) as u64;
        // OffMeshLink contains a String, so we use size_of plus an
        // average-tag overhead approximation. Counting just size_of is a
        // safe under-estimate; the editor uses this as a rough indicator.
        let off_mesh_bytes = (mesh.off_mesh_links().len()
            * std::mem::size_of::<crate::off_mesh_link::OffMeshLink>())
            as u64;
        let estimated_bytes = vertex_bytes
            + polygon_bytes
            + area_bytes
            + detail_vertex_bytes
            + detail_triangle_bytes
            + off_mesh_bytes;
        let (bmin, bmax) = mesh.bounds();
        Some(crate::debug::NavMeshStats {
            vertex_count,
            polygon_count,
            off_mesh_link_count,
            estimated_bytes,
            bounds_min: bmin,
            bounds_max: bmax,
        })
    }

    /// Mutable accessor for the query engine of the given agent type. Used
    /// by C# scripts to override per-area traversal costs at runtime.
    pub fn query_mut(&mut self, agent_type_id: u32) -> Option<&mut NavMeshQuery> {
        self.queries.get_mut(&agent_type_id)
    }

    /// Re-carve the base navmesh for `agent_type_id` using the supplied
    /// obstacle footprints (CCW polygons on the XZ plane, already expanded
    /// by the relevant agent radius). The resulting carved variant is
    /// stored in `carved_meshes` and used to back [`Self::get_query`].
    ///
    /// Calling with an empty `obstacles` slice is equivalent to
    /// [`Self::clear_carved`] -- the carved variant is dropped and the base
    /// mesh is restored.
    ///
    /// This overload preserves the v1 carving behavior: every obstacle is
    /// treated as having unbounded vertical extent, so polygons at any
    /// floor whose XZ projection overlaps the footprint will be removed.
    /// Per-floor carving for multi-storey navmeshes uses
    /// [`Self::recarve_with_volumes`].
    pub fn recarve(&mut self, agent_type_id: u32, obstacles: &[Vec<Vec2>]) {
        if obstacles.is_empty() {
            self.clear_carved(agent_type_id);
            return;
        }
        let volumes: Vec<ObstacleVolume> = obstacles
            .iter()
            .map(|f| ObstacleVolume {
                footprint_xz: f.clone(),
                y_min: f32::NEG_INFINITY,
                y_max: f32::INFINITY,
            })
            .collect();
        self.recarve_with_volumes(agent_type_id, &volumes);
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
    pub fn recarve_with_volumes(&mut self, agent_type_id: u32, obstacles: &[ObstacleVolume]) {
        if obstacles.is_empty() {
            self.clear_carved(agent_type_id);
            return;
        }
        let base = match self.navmeshes.get(&agent_type_id).cloned() {
            Some(arc) => arc,
            None => return,
        };
        let carved = carve_navmesh(&base, obstacles, 6);
        let arc = Arc::new(carved);
        let mut query = NavMeshQuery::new(arc.clone());
        self.apply_configured_costs_to(&mut query);
        self.queries.insert(agent_type_id, query);
        self.carved_meshes.insert(agent_type_id, arc);
        self.bump_generation(agent_type_id);
    }

    /// Drop the carved variant for `agent_type_id` and rebuild the query
    /// engine against the base navmesh. No-op when no carved variant
    /// exists.
    pub fn clear_carved(&mut self, agent_type_id: u32) {
        if self.carved_meshes.remove(&agent_type_id).is_none() {
            return;
        }
        if let Some(base) = self.navmeshes.get(&agent_type_id).cloned() {
            let mut query = NavMeshQuery::new(base);
            self.apply_configured_costs_to(&mut query);
            self.queries.insert(agent_type_id, query);
        } else {
            self.queries.remove(&agent_type_id);
        }
        self.bump_generation(agent_type_id);
    }

    /// Whether `agent_type_id` currently has a carved variant installed.
    pub fn is_carved(&self, agent_type_id: u32) -> bool {
        self.carved_meshes.contains_key(&agent_type_id)
    }

    /// Register a tiled navmesh for the given agent type. When present,
    /// [`Self::find_path`] dispatches through [`TiledNavMeshQuery`] instead
    /// of the single-mesh [`NavMeshQuery`]. Returns the previously-registered
    /// tiled navmesh, if any. The supplied `Arc` is shared with the
    /// scripting FFI handle registry so tile load/unload events on either
    /// side are reflected here without re-registration.
    pub fn register_tiled_navmesh(
        &mut self,
        agent_type_id: u32,
        mesh: Arc<TiledNavMesh>,
    ) -> Option<Arc<TiledNavMesh>> {
        self.tiled_navmeshes.insert(agent_type_id, mesh)
    }

    /// Drop the tiled-navmesh registration for the given agent type, falling
    /// back to the single-mesh [`NavMeshQuery`] (if any) on subsequent
    /// queries. Returns the previously-registered tiled navmesh, if any.
    pub fn unregister_tiled_navmesh(&mut self, agent_type_id: u32) -> Option<Arc<TiledNavMesh>> {
        self.tiled_navmeshes.remove(&agent_type_id)
    }

    /// Borrow the tiled navmesh registered for the given agent type, if any.
    pub fn tiled_navmesh(&self, agent_type_id: u32) -> Option<&Arc<TiledNavMesh>> {
        self.tiled_navmeshes.get(&agent_type_id)
    }

    /// Synchronous pathfinding through the query engine. When a tiled navmesh
    /// is registered for the requested agent type, the query is routed
    /// through [`TiledNavMeshQuery`]; otherwise the single-mesh
    /// [`NavMeshQuery`] is used.
    pub fn find_path(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> NavPath {
        if let Some(tiled) = self.tiled_navmeshes.get(&agent_type_id) {
            let query = TiledNavMeshQuery::new(tiled.clone());
            return query.find_path(start, goal);
        }
        match self.get_query(agent_type_id) {
            Some(query) => query.find_path(start, goal),
            None => NavPath::empty(),
        }
    }

    /// Asynchronous pathfinding. Clones the navmesh `Arc` and area-cost table
    /// onto a background thread and returns a [`PathHandle`] backed by a
    /// `flume::bounded(1)` channel. Returns an immediately-resolved empty
    /// handle when no navmesh is loaded for the requested agent type.
    pub fn find_path_async(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> PathHandle {
        let query = match self.get_query(agent_type_id) {
            Some(q) => q,
            None => return PathHandle::ready(NavPath::empty()),
        };
        let navmesh = query.navmesh().clone();
        let area_costs = query.area_costs_snapshot();
        let (tx, rx) = flume::bounded::<NavPath>(1);
        std::thread::spawn(move || {
            let path = compute_path(&navmesh, &area_costs, start, goal);
            let _ = tx.send(path);
        });
        PathHandle::from_receiver(rx)
    }

    /// Find the nearest point on the navmesh to `pos` for the given agent type.
    pub fn sample_position(
        &self,
        pos: Vec3,
        max_distance: f32,
        agent_type_id: u32,
    ) -> Option<NavMeshHit> {
        self.get_query(agent_type_id)
            .and_then(|q| q.sample_position(pos, max_distance))
    }

    /// Whether `goal` is reachable from `start` for the given agent type.
    pub fn is_reachable(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> bool {
        match self.get_query(agent_type_id) {
            Some(query) => query.is_reachable(start, goal),
            None => false,
        }
    }

    /// Registered agent types.
    pub fn agent_types(&self) -> &[AgentType] {
        &self.agent_types
    }

    /// Bake one navmesh per agent type defined in `config` from `builder` and
    /// install each result. Returns the per-type bake results in input
    /// order; navmeshes that bake successfully are loaded via
    /// [`Self::load_navmesh`]. Failed bakes leave the existing navmesh (if
    /// any) untouched.
    pub fn bake_all_from_config(
        &mut self,
        builder: &crate::bake::NavMeshBuilder,
        config: &crate::config::NavigationConfig,
        settings: &crate::bake::NavMeshBakeSettings,
    ) -> Vec<(u32, Result<(), crate::bake::BakeError>)> {
        let agent_types: Vec<AgentType> = if config.agent_types.is_empty() {
            // Empty list means "bake for every type already known to the
            // navigation world", which makes the common one-type project
            // configurable with zero TOML.
            self.agent_types.clone()
        } else {
            config.agent_types.clone()
        };
        let bake_results = builder.bake_for_agent_types(&agent_types, settings);
        let mut out: Vec<(u32, Result<(), crate::bake::BakeError>)> =
            Vec::with_capacity(bake_results.len());
        for (id, result) in bake_results {
            match result {
                Ok(mesh) => {
                    self.load_navmesh(id, mesh);
                    out.push((id, Ok(())));
                }
                Err(e) => out.push((id, Err(e))),
            }
        }
        out
    }

    /// Convenience for editor / runtime code that already has an ECS world:
    /// collect ECS-authored off-mesh links and area modifiers from `world`,
    /// install them on `builder`, and bake every agent type defined in
    /// `config`. Returns the per-type bake results.
    pub fn bake_all_from_world(
        &mut self,
        world: &acacia_ecs::world::World,
        builder: &mut crate::bake::NavMeshBuilder,
        config: &crate::config::NavigationConfig,
        settings: &crate::bake::NavMeshBakeSettings,
    ) -> Vec<(u32, Result<(), crate::bake::BakeError>)> {
        builder.add_off_mesh_links_from_world(world);
        builder.add_area_modifiers_from_world(world);
        self.bake_all_from_config(builder, config, settings)
    }

    /// Registered area definitions.
    pub fn area_definitions(&self) -> &[NavMeshArea] {
        &self.area_definitions
    }

    /// Borrow the contained RVO simulation. The standalone [`RvoSimulation`]
    /// resource is the canonical instance used by systems; this accessor is
    /// retained for spec compatibility.
    pub fn rvo(&self) -> &RvoSimulation {
        &self.rvo
    }

    /// Mutable accessor for the contained RVO simulation.
    pub fn rvo_mut(&mut self) -> &mut RvoSimulation {
        &mut self.rvo
    }
}

impl Default for NavigationWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NavigationWorld {}

/// Standalone path computation used by [`NavigationWorld::find_path_async`].
/// Mirrors the body of [`NavMeshQuery::find_path`] but operates on the
/// cloned navmesh `Arc` so the background thread does not need to borrow the
/// query.
fn compute_path(
    navmesh: &Arc<NavMesh>,
    area_costs: &[f32; MAX_AREAS],
    start: Vec3,
    goal: Vec3,
) -> NavPath {
    let query = NavMeshQuery::new(navmesh.clone());
    let extents = crate::query::default_extents();
    let (start_poly, start_proj) = match query.find_nearest_poly(start, extents) {
        Some(hit) => hit,
        None => return NavPath::empty(),
    };
    let (goal_poly, goal_proj) = match query.find_nearest_poly(goal, extents) {
        Some(hit) => hit,
        None => return NavPath::empty(),
    };
    pathfind::find_path(
        navmesh, area_costs, start_poly, start_proj, goal_poly, goal_proj,
    )
}

/// Handle returned by [`NavigationWorld::find_path_async`]. Polled for
/// completion and consumed via [`Self::try_take`]. Internally backed by a
/// `flume::bounded(1)` receiver populated by the worker thread.
pub struct PathHandle {
    state: PathHandleState,
}

enum PathHandleState {
    Ready(Option<NavPath>),
    Pending(flume::Receiver<NavPath>),
}

impl PathHandle {
    /// Construct a handle whose result is already available.
    pub fn ready(path: NavPath) -> Self {
        Self {
            state: PathHandleState::Ready(Some(path)),
        }
    }

    /// Construct an immediately-resolved handle holding an empty path.
    pub fn ready_empty() -> Self {
        Self::ready(NavPath::empty())
    }

    /// Construct a handle backed by a worker channel.
    pub(crate) fn from_receiver(rx: flume::Receiver<NavPath>) -> Self {
        Self {
            state: PathHandleState::Pending(rx),
        }
    }

    /// Whether the result is ready to be taken. Polls the underlying channel
    /// non-blockingly and promotes a received value into the cached slot.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            PathHandleState::Ready(Some(_)) => true,
            PathHandleState::Ready(None) => false,
            PathHandleState::Pending(rx) => !rx.is_empty() || rx.is_disconnected(),
        }
    }

    /// Take the result if it is ready. Returns `None` when the handle is
    /// still pending or has already been consumed.
    pub fn try_take(&mut self) -> Option<NavPath> {
        match &mut self.state {
            PathHandleState::Ready(slot) => slot.take(),
            PathHandleState::Pending(rx) => match rx.try_recv() {
                Ok(path) => {
                    self.state = PathHandleState::Ready(None);
                    Some(path)
                }
                Err(flume::TryRecvError::Empty) => None,
                Err(flume::TryRecvError::Disconnected) => {
                    // Worker died without producing a result: surface an empty
                    // path so callers do not stall forever.
                    self.state = PathHandleState::Ready(None);
                    Some(NavPath::empty())
                }
            },
        }
    }

    /// Block until the result is available, then consume it. Intended for
    /// test / fallback use; production callers should poll via
    /// [`Self::try_take`].
    pub fn wait(mut self) -> NavPath {
        match std::mem::replace(&mut self.state, PathHandleState::Ready(None)) {
            PathHandleState::Ready(slot) => slot.unwrap_or_else(NavPath::empty),
            PathHandleState::Pending(rx) => rx.recv().unwrap_or_else(|_| NavPath::empty()),
        }
    }
}
