//! The loaded 2D navmeshes, one per agent type, and the queries over them.

use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{JobHandle, Vector2, WorkerPool};
use acacia_ecs::{Resource, World};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::rvo::{RvoAgentRegistry, RvoSimulation};
use glam::Vec2;

use crate::NavPath2D;
use crate::bake::BakeError2D;
use crate::nav_mesh::NavMesh2D;
use crate::query::{NavMeshHit2D, NavMeshQuery2D};
use crate::settings::NavigationSettings2D;
use crate::systems::ObservedObstacle2D;

/// The most threads one world finds paths on.
const MAX_PATH_WORKERS: usize = 4;

/// Every loaded 2D navmesh with its query, keyed by agent type.
#[derive(Debug)]
pub struct NavigationWorld2D {
    queries: HashMap<NavAgentTypeId, NavMeshQuery2D>,
    base_meshes: HashMap<NavAgentTypeId, Arc<NavMesh2D>>,
    carved_footprints: HashMap<NavAgentTypeId, Vec<Vec<Vec2>>>,
    failed_carve_footprints: HashMap<NavAgentTypeId, Vec<Vec<Vec2>>>,
    pub(crate) auto_baked: HashSet<NavAgentTypeId>,
    pub(crate) obstacles: HashMap<acacia_core::Entity, ObservedObstacle2D>,
    /// The agent types whose carve is the one `obstacles` gives. The
    /// obstacle system carves the others; any change to `obstacles` or to
    /// an agent type's navmesh or carve takes it out.
    pub(crate) carve_current: HashSet<NavAgentTypeId>,
    /// Bumped on every load and unload, so agents drop paths planned on an
    /// older navmesh.
    generations: HashMap<NavAgentTypeId, u32>,
    /// The costs synced last, copied into each navmesh loaded later.
    pub(crate) area_costs: NavAreaCosts,
    /// Where [`Self::find_path_async`] finds paths.
    path_workers: WorkerPool,
}

impl Default for NavigationWorld2D {
    fn default() -> Self {
        Self {
            queries: HashMap::new(),
            base_meshes: HashMap::new(),
            carved_footprints: HashMap::new(),
            failed_carve_footprints: HashMap::new(),
            auto_baked: HashSet::new(),
            obstacles: HashMap::new(),
            carve_current: HashSet::new(),
            generations: HashMap::new(),
            area_costs: NavAreaCosts::default(),
            path_workers: WorkerPool::new("acacia-navigation2d-path", MAX_PATH_WORKERS),
        }
    }
}

impl Resource for NavigationWorld2D {}

/// The 2D world's local avoidance: its RVO simulation and the agents the 2D
/// agent system keeps in it.
#[derive(Default)]
pub struct Avoidance2D {
    pub simulation: RvoSimulation,
    pub registry: RvoAgentRegistry,
}

impl Resource for Avoidance2D {}

impl NavigationWorld2D {
    /// A world with no navmesh loaded and the built-in area costs.
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn bake_scene(world: &mut World, agent_type_id: NavAgentTypeId) -> Result<(), BakeError2D> {
        let mut config = world
            .get_resource::<acacia_navigation::settings::NavigationSettings>()
            .map(|config| config.clone())
            .unwrap_or_default();
        if config.agent_types.is_empty() {
            config
                .agent_types
                .push(acacia_navigation::agent_type::AgentType::default());
        }
        let agent_type = config
            .agent_types
            .iter()
            .find(|agent| agent.id == agent_type_id)
            .ok_or(BakeError2D::UnknownAgentType(agent_type_id.0))?;
        let settings = world
            .get_resource::<NavigationSettings2D>()
            .map(|config| config.clone())
            .unwrap_or_default();
        let nav_mesh = crate::collect::scene_builder(world).bake(agent_type, &settings.bake)?;
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        let mut nav_world = world.resource_mut::<Self>();
        nav_world.sync_area_costs(&costs);
        nav_world.load_nav_mesh(agent_type_id, nav_mesh);
        Ok(())
    }

    /// Load `nav_mesh` for `agent_type_id` with the costs synced last,
    /// replacing the one loaded before.
    pub(crate) fn load_nav_mesh(&mut self, agent_type_id: NavAgentTypeId, nav_mesh: NavMesh2D) {
        let nav_mesh = Arc::new(nav_mesh);
        self.base_meshes.insert(agent_type_id, nav_mesh.clone());
        self.carve_current.remove(&agent_type_id);
        self.carved_footprints.remove(&agent_type_id);
        self.failed_carve_footprints.remove(&agent_type_id);
        self.auto_baked.remove(&agent_type_id);
        let mut query = NavMeshQuery2D::new(nav_mesh);
        query.set_area_costs(acacia_navigation::engine::area_costs_for_agent(
            &self.area_costs,
            agent_type_id,
        ));
        self.queries.insert(agent_type_id, query);
        self.bump_generation(agent_type_id);
    }

    /// Drop the navmesh of `agent_type_id`.
    pub(crate) fn unload_nav_mesh(&mut self, agent_type_id: NavAgentTypeId) {
        self.base_meshes.remove(&agent_type_id);
        self.carve_current.remove(&agent_type_id);
        self.carved_footprints.remove(&agent_type_id);
        self.failed_carve_footprints.remove(&agent_type_id);
        self.auto_baked.remove(&agent_type_id);
        self.queries.remove(&agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// The query over the navmesh of `agent_type_id`, if one is loaded.
    pub(crate) fn query(&self, agent_type_id: NavAgentTypeId) -> Option<&NavMeshQuery2D> {
        self.queries.get(&agent_type_id)
    }

    /// The agent types with a navmesh loaded, ascending.
    pub fn loaded_agent_types(&self) -> Vec<NavAgentTypeId> {
        let mut agent_types: Vec<NavAgentTypeId> = self.base_meshes.keys().copied().collect();
        agent_types.sort_unstable();
        agent_types
    }

    /// Bake-time statistics for the navmesh loaded for `agent_type_id`, or
    /// `None` when none is loaded. When obstacles have carved the navmesh,
    /// stats reflect the active carved mesh.
    pub(crate) fn nav_mesh_stats(&self, agent_type_id: NavAgentTypeId) -> Option<crate::nav_mesh::NavMeshStats2D> {
        let query = self.queries.get(&agent_type_id)?;
        let mesh = query.nav_mesh();
        let (bounds_min, bounds_max) = mesh.bounds();
        Some(crate::nav_mesh::NavMeshStats2D {
            vertex_count: mesh.vertices().len() as u32,
            polygon_count: mesh.polygons().len() as u32,
            estimated_bytes: mesh.estimated_bytes(),
            bounds_min,
            bounds_max,
        })
    }

    /// How often the navmesh of `agent_type_id` was loaded or unloaded, or
    /// `0` when it never was.
    pub fn nav_mesh_generation(&self, agent_type_id: NavAgentTypeId) -> u32 {
        self.generations.get(&agent_type_id).copied().unwrap_or(0)
    }

    /// Copy each agent type's costs into its query, and keep them for
    /// navmeshes loaded later.
    pub(crate) fn sync_area_costs(&mut self, costs: &NavAreaCosts) {
        self.area_costs = costs.clone();
        for (agent_type_id, query) in &mut self.queries {
            query.set_area_costs(acacia_navigation::engine::area_costs_for_agent(
                &self.area_costs,
                *agent_type_id,
            ));
        }
    }

    pub(crate) fn agent_radius(&self, agent_type_id: NavAgentTypeId) -> f32 {
        self.base_meshes
            .get(&agent_type_id)
            .map_or(0.0, |mesh| mesh.agent_radius)
    }

    /// Subtract already-expanded world-space footprints from the original mesh.
    pub(crate) fn recarve(&mut self, agent_type_id: NavAgentTypeId, footprints: &[Vec<Vec2>]) {
        self.recarve_with(agent_type_id, footprints, crate::bake_mesh::build_mesh);
    }

    fn recarve_with<F>(&mut self, agent_type_id: NavAgentTypeId, footprints: &[Vec<Vec2>], build: F)
    where
        F: FnOnce(NavAgentTypeId, Vec<(Vec<Vec2>, u8)>, u8) -> Result<NavMesh2D, BakeError2D>,
    {
        self.carve_current.remove(&agent_type_id);
        if footprints.is_empty() {
            self.clear_carved(agent_type_id);
            return;
        }
        if self
            .failed_carve_footprints
            .get(&agent_type_id)
            .is_some_and(|failed| footprints_equal(failed, footprints))
        {
            return;
        }
        if self
            .carved_footprints
            .get(&agent_type_id)
            .is_some_and(|previous| footprints_equal(previous, footprints))
        {
            self.failed_carve_footprints.remove(&agent_type_id);
            return;
        }
        let Some(base) = self.base_meshes.get(&agent_type_id) else {
            return;
        };
        let blocked = acacia_navigation::geometry::union(
            &footprints
                .iter()
                .cloned()
                .map(acacia_navigation::geometry::PolygonWithHoles::simple)
                .collect::<Vec<_>>(),
        );
        let mut polygons = Vec::new();
        for polygon in base.polygons() {
            let points = polygon
                .vertex_indices
                .iter()
                .map(|&vertex| base.vertices()[vertex as usize])
                .collect();
            let free = acacia_navigation::geometry::subtract(
                &[acacia_navigation::geometry::PolygonWithHoles::simple(points)],
                &blocked,
            );
            polygons.extend(
                acacia_navigation::geometry::convex_partition(&free, usize::from(base.max_verts_per_poly))
                    .into_iter()
                    .map(|points| (points, polygon.area)),
            );
        }
        match build(agent_type_id, polygons, base.max_verts_per_poly) {
            Ok(mesh) => {
                let mut query = NavMeshQuery2D::new(Arc::new(mesh));
                query.set_area_costs(acacia_navigation::engine::area_costs_for_agent(
                    &self.area_costs,
                    agent_type_id,
                ));
                self.queries.insert(agent_type_id, query);
            }
            Err(BakeError2D::NoWalkableArea) => {
                self.queries.remove(&agent_type_id);
            }
            Err(error) => {
                tracing::warn!("2D navmesh carving failed for agent {}: {error}", agent_type_id.0);
                self.failed_carve_footprints.insert(agent_type_id, footprints.to_vec());
                return;
            }
        }
        self.failed_carve_footprints.remove(&agent_type_id);
        self.carved_footprints.insert(agent_type_id, footprints.to_vec());
        self.bump_generation(agent_type_id);
    }

    pub(crate) fn clear_carved(&mut self, agent_type_id: NavAgentTypeId) {
        self.carve_current.remove(&agent_type_id);
        self.failed_carve_footprints.remove(&agent_type_id);
        if self.carved_footprints.remove(&agent_type_id).is_none() {
            return;
        }
        if let Some(base) = self.base_meshes.get(&agent_type_id) {
            let mut query = NavMeshQuery2D::new(base.clone());
            query.set_area_costs(acacia_navigation::engine::area_costs_for_agent(
                &self.area_costs,
                agent_type_id,
            ));
            self.queries.insert(agent_type_id, query);
            self.bump_generation(agent_type_id);
        }
    }

    /// [`NavMeshQuery2D::find_path`] for `agent_type_id`; empty when no
    /// navmesh is loaded for it.
    pub fn find_path(&self, start: Vector2, goal: Vector2, agent_type_id: NavAgentTypeId) -> NavPath2D {
        self.query(agent_type_id).map_or_else(NavPath2D::empty, |query| {
            query.find_path(start.to_glam(), goal.to_glam())
        })
    }

    /// [`Self::find_path`] on a worker thread. The handle resolves at once
    /// to an empty path when no navmesh is loaded for `agent_type_id`, and to
    /// the path found here when no worker thread can start.
    pub fn find_path_async(&self, start: Vector2, goal: Vector2, agent_type_id: NavAgentTypeId) -> PathHandle2D {
        let Some(query) = self.query(agent_type_id) else {
            return PathHandle2D::ready_empty();
        };
        let worker_query = query.clone();
        match self
            .path_workers
            .spawn(move || worker_query.find_path(start.to_glam(), goal.to_glam()))
        {
            Some(job) => PathHandle2D {
                state: PathState::Pending(job),
            },
            None => PathHandle2D::ready(query.find_path(start.to_glam(), goal.to_glam())),
        }
    }

    /// [`NavMeshQuery2D::sample_position`] for `agent_type_id`.
    pub fn sample_position(
        &self,
        pos: Vector2,
        max_distance: f32,
        agent_type_id: NavAgentTypeId,
    ) -> Option<NavMeshHit2D> {
        self.query(agent_type_id)?.sample_position(pos.to_glam(), max_distance)
    }

    /// Trace a segment from `start` to `end` over the navmesh of
    /// `agent_type_id`. Returns where the segment leaves the navmesh, or
    /// `None` when it stays on the navmesh up to `end` or no navmesh is
    /// loaded. The hit names no polygon: its `polygon_index` is `u32::MAX`.
    pub fn raycast(&self, start: Vector2, end: Vector2, agent_type_id: NavAgentTypeId) -> Option<NavMeshHit2D> {
        let result = self.query(agent_type_id)?.raycast(start.to_glam(), end.to_glam());
        (!result.hit).then(|| NavMeshHit2D {
            position: result.position.to_script(),
            normal: result.normal.to_script(),
            distance: result.distance,
            polygon_index: u32::MAX,
            area: NavAreaId::default(),
        })
    }

    /// [`NavMeshQuery2D::is_reachable`] for `agent_type_id`; `false` when no
    /// navmesh is loaded for it.
    pub fn is_reachable(&self, start: Vector2, goal: Vector2, agent_type_id: NavAgentTypeId) -> bool {
        self.query(agent_type_id)
            .is_some_and(|query| query.is_reachable(start.to_glam(), goal.to_glam()))
    }

    fn bump_generation(&mut self, agent_type_id: NavAgentTypeId) {
        let generation = self.generations.entry(agent_type_id).or_insert(0);
        *generation = generation.saturating_add(1);
    }
}

/// A path being found by [`NavigationWorld2D::find_path_async`].
#[derive(Debug)]
pub struct PathHandle2D {
    state: PathState,
}

#[derive(Debug)]
enum PathState {
    /// The path, until it is taken.
    Ready(Option<NavPath2D>),
    Pending(JobHandle<NavPath2D>),
}

impl PathHandle2D {
    /// A handle holding `path` already.
    pub(crate) fn ready(path: NavPath2D) -> Self {
        Self {
            state: PathState::Ready(Some(path)),
        }
    }

    /// A handle holding an empty path already.
    pub(crate) fn ready_empty() -> Self {
        Self::ready(NavPath2D::empty())
    }

    /// Whether [`Self::try_take`] would return the path now.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            PathState::Ready(path) => path.is_some(),
            PathState::Pending(job) => job.is_finished(),
        }
    }

    /// The path once it is found, taken once. A query that panicked yields
    /// an empty path.
    pub fn try_take(&mut self) -> Option<NavPath2D> {
        if !self.is_complete() {
            return None;
        }
        match std::mem::replace(&mut self.state, PathState::Ready(None)) {
            PathState::Ready(path) => path,
            PathState::Pending(job) => Some(job.wait().unwrap_or_else(|_| NavPath2D::empty())),
        }
    }

    /// Block until the path is found, then take it. Tests wait; the engine
    /// and scripts poll through [`Self::try_take`].
    #[cfg(test)]
    pub(crate) fn wait(self) -> NavPath2D {
        match self.state {
            PathState::Ready(path) => path.unwrap_or_else(NavPath2D::empty),
            PathState::Pending(job) => job.wait().unwrap_or_else(|_| NavPath2D::empty()),
        }
    }
}

fn footprints_equal(left: &[Vec<Vec2>], right: &[Vec<Vec2>]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| coord_eq(p.x, q.x) && coord_eq(p.y, q.y)))
}

fn coord_eq(a: f32, b: f32) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

#[cfg(test)]
#[path = "tests/world/mod.rs"]
mod tests;
