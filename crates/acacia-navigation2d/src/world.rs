//! The loaded 2D navmeshes, one per agent type, and the queries over them.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use acacia_ecs::{Resource, World};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::rvo::{RvoAgentRegistry, RvoSimulation};
use glam::Vec2;

use crate::bake::BakeError2D;
use crate::config::NavigationConfig2D;
use crate::navmesh::NavMesh2D;
use crate::path::NavPath2D;
use crate::query::{NavMeshHit2D, NavMeshQuery2D, NavMeshRaycastResult2D};

/// Every loaded 2D navmesh with its query, keyed by agent type.
#[derive(Debug, Default)]
pub struct NavigationWorld2D {
    queries: HashMap<u32, NavMeshQuery2D>,
    /// Bumped on every load and unload, so agents drop paths planned on an
    /// older navmesh.
    generations: HashMap<u32, u32>,
    /// The costs synced last, copied into each navmesh loaded later.
    pub(crate) area_costs: NavAreaCosts,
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

    pub fn bake_scene(world: &mut World, agent_type_id: u32) -> Result<(), BakeError2D> {
        let mut config = world
            .get_resource::<acacia_navigation::config::NavigationConfig>()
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
            .ok_or(BakeError2D::UnknownAgentType(agent_type_id))?;
        let settings = world
            .get_resource::<NavigationConfig2D>()
            .map(|config| config.clone())
            .unwrap_or_default();
        let navmesh = crate::collect::scene_builder(world).bake(agent_type, &settings.bake)?;
        let costs = world
            .get_resource::<NavAreaCosts>()
            .map(|costs| costs.clone())
            .unwrap_or_default();
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::new());
        }
        let nav_world = world.resource_mut::<Self>();
        nav_world.sync_area_costs(&costs);
        nav_world.load_navmesh(agent_type_id, navmesh);
        Ok(())
    }

    /// Load `navmesh` for `agent_type_id` with the costs synced last,
    /// replacing the one loaded before.
    pub fn load_navmesh(&mut self, agent_type_id: u32, navmesh: NavMesh2D) {
        let mut query = NavMeshQuery2D::new(Arc::new(navmesh));
        query.set_area_costs(self.area_costs.costs(agent_type_id));
        self.queries.insert(agent_type_id, query);
        self.bump_generation(agent_type_id);
    }

    /// Drop the navmesh of `agent_type_id`.
    pub fn unload_navmesh(&mut self, agent_type_id: u32) {
        self.queries.remove(&agent_type_id);
        self.bump_generation(agent_type_id);
    }

    /// The query over the navmesh of `agent_type_id`, if one is loaded.
    pub fn get_query(&self, agent_type_id: u32) -> Option<&NavMeshQuery2D> {
        self.queries.get(&agent_type_id)
    }

    /// The agent types with a navmesh loaded, ascending.
    pub fn loaded_agent_types(&self) -> Vec<u32> {
        let mut agent_types: Vec<u32> = self.queries.keys().copied().collect();
        agent_types.sort_unstable();
        agent_types
    }

    /// How often the navmesh of `agent_type_id` was loaded or unloaded, or
    /// `0` when it never was.
    pub fn navmesh_generation(&self, agent_type_id: u32) -> u32 {
        self.generations.get(&agent_type_id).copied().unwrap_or(0)
    }

    /// Copy each agent type's costs into its query, and keep them for
    /// navmeshes loaded later.
    pub fn sync_area_costs(&mut self, costs: &NavAreaCosts) {
        self.area_costs = costs.clone();
        for (agent_type_id, query) in &mut self.queries {
            query.set_area_costs(self.area_costs.costs(*agent_type_id));
        }
    }

    /// [`NavMeshQuery2D::find_path`] for `agent_type_id`; empty when no
    /// navmesh is loaded for it.
    pub fn find_path(&self, start: Vec2, goal: Vec2, agent_type_id: u32) -> NavPath2D {
        self.get_query(agent_type_id)
            .map_or_else(NavPath2D::empty, |query| query.find_path(start, goal))
    }

    /// [`Self::find_path`] on a worker thread.
    pub fn find_path_async(&self, start: Vec2, goal: Vec2, agent_type_id: u32) -> PathHandle2D {
        let Some(query) = self.get_query(agent_type_id).cloned() else {
            return PathHandle2D::ready_empty();
        };
        PathHandle2D {
            state: PathState::Pending(std::thread::spawn(move || query.find_path(start, goal))),
        }
    }

    /// [`NavMeshQuery2D::sample_position`] for `agent_type_id`.
    pub fn sample_position(
        &self,
        pos: Vec2,
        max_distance: f32,
        agent_type_id: u32,
    ) -> Option<NavMeshHit2D> {
        self.get_query(agent_type_id)?
            .sample_position(pos, max_distance)
    }

    /// [`NavMeshQuery2D::raycast`] for `agent_type_id`; `None` when no
    /// navmesh is loaded for it.
    pub fn raycast(
        &self,
        start: Vec2,
        end: Vec2,
        agent_type_id: u32,
    ) -> Option<NavMeshRaycastResult2D> {
        Some(self.get_query(agent_type_id)?.raycast(start, end))
    }

    /// [`NavMeshQuery2D::is_reachable`] for `agent_type_id`; `false` when no
    /// navmesh is loaded for it.
    pub fn is_reachable(&self, start: Vec2, goal: Vec2, agent_type_id: u32) -> bool {
        self.get_query(agent_type_id)
            .is_some_and(|query| query.is_reachable(start, goal))
    }

    fn bump_generation(&mut self, agent_type_id: u32) {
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
    Pending(JoinHandle<NavPath2D>),
}

impl PathHandle2D {
    /// A handle holding `path` already.
    pub fn ready(path: NavPath2D) -> Self {
        Self {
            state: PathState::Ready(Some(path)),
        }
    }

    /// A handle holding an empty path already.
    pub fn ready_empty() -> Self {
        Self::ready(NavPath2D::empty())
    }

    /// Whether [`Self::try_take`] would return the path now.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            PathState::Ready(path) => path.is_some(),
            PathState::Pending(worker) => worker.is_finished(),
        }
    }

    /// The path once it is found, taken once. A worker that panicked yields
    /// an empty path.
    pub fn try_take(&mut self) -> Option<NavPath2D> {
        if !self.is_complete() {
            return None;
        }
        match std::mem::replace(&mut self.state, PathState::Ready(None)) {
            PathState::Ready(path) => path,
            PathState::Pending(worker) => {
                Some(worker.join().unwrap_or_else(|_| NavPath2D::empty()))
            }
        }
    }

    /// Block until the path is found, then take it.
    pub fn wait(self) -> NavPath2D {
        match self.state {
            PathState::Ready(path) => path.unwrap_or_else(NavPath2D::empty),
            PathState::Pending(worker) => worker.join().unwrap_or_else(|_| NavPath2D::empty()),
        }
    }
}

#[cfg(test)]
#[path = "tests/world/mod.rs"]
mod tests;
