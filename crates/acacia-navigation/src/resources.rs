//! Runtime navigation world resource. Holds all loaded navmeshes keyed by
//! agent type, the shared RVO simulation, agent type definitions, and area
//! cost overrides.

use std::sync::Arc;

use acacia_ecs::Resource;
use glam::Vec3;
use hashbrown::HashMap;

use crate::agent_type::AgentType;
use crate::area::{NavMeshArea, MAX_AREAS};
use crate::navmesh::NavMesh;
use crate::path::NavPath;
use crate::pathfind;
use crate::query::{NavMeshHit, NavMeshQuery};
use crate::rvo::RvoSimulation;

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
        }
    }

    /// Install a baked navmesh for the given agent type. Replaces any
    /// previous navmesh for that type and constructs a fresh query engine.
    pub fn load_navmesh(&mut self, agent_type_id: u32, navmesh: NavMesh) {
        let arc = Arc::new(navmesh);
        self.queries
            .insert(agent_type_id, NavMeshQuery::new(arc.clone()));
        self.navmeshes.insert(agent_type_id, arc);
    }

    /// Remove a navmesh and its query engine for the given agent type.
    pub fn unload_navmesh(&mut self, agent_type_id: u32) {
        self.navmeshes.remove(&agent_type_id);
        self.queries.remove(&agent_type_id);
        self.carved_meshes.remove(&agent_type_id);
    }

    /// Borrow the query engine for the given agent type, if a navmesh has
    /// been loaded.
    pub fn get_query(&self, agent_type_id: u32) -> Option<&NavMeshQuery> {
        self.queries.get(&agent_type_id)
    }

    /// Synchronous pathfinding through the query engine.
    pub fn find_path(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> NavPath {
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
