//! Runtime navigation world resource. Holds all loaded navmeshes keyed by
//! agent type, the shared RVO simulation, agent type definitions, and area
//! cost overrides.

use std::sync::Arc;

use acacia_ecs::Resource;
use glam::Vec3;
use hashbrown::HashMap;

use crate::agent_type::AgentType;
use crate::area::NavMeshArea;
use crate::navmesh::NavMesh;
use crate::path::NavPath;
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

    /// Synchronous pathfinding. Foundation routes through the query engine,
    /// which returns [`NavPath::empty`] until the pathfind branch lands.
    pub fn find_path(&self, start: Vec3, goal: Vec3, agent_type_id: u32) -> NavPath {
        match self.get_query(agent_type_id) {
            Some(query) => query.find_path(start, goal),
            None => NavPath::empty(),
        }
    }

    /// Asynchronous pathfinding. Foundation stub: returns a handle that is
    /// immediately complete and yields an empty path on `try_take`.
    pub fn find_path_async(&self, _start: Vec3, _goal: Vec3, _agent_type_id: u32) -> PathHandle {
        PathHandle::ready_empty()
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

/// Handle returned by [`NavigationWorld::find_path_async`]. Polled for
/// completion and consumed via [`Self::try_take`].
///
/// Foundation provides only the immediately-resolved empty variant; the
/// pathfind branch implements the background thread oneshot.
pub struct PathHandle {
    state: PathHandleState,
}

#[allow(dead_code)] // Pending variant constructed by the pathfind branch
enum PathHandleState {
    Ready(Option<NavPath>),
    Pending,
}

impl PathHandle {
    /// Construct a handle whose result is already available (an empty path).
    pub fn ready_empty() -> Self {
        Self {
            state: PathHandleState::Ready(Some(NavPath::empty())),
        }
    }

    /// Construct a handle that is still pending. Reserved for the pathfind
    /// branch, which will replace the inner representation with a oneshot
    /// receiver.
    #[allow(dead_code)] // constructed by the pathfind branch
    pub(crate) fn pending() -> Self {
        Self {
            state: PathHandleState::Pending,
        }
    }

    /// Whether the result is ready to be taken.
    pub fn is_complete(&self) -> bool {
        matches!(self.state, PathHandleState::Ready(Some(_)))
    }

    /// Take the result if it is ready. Returns `None` when the handle is
    /// still pending or has already been consumed.
    pub fn try_take(&mut self) -> Option<NavPath> {
        match &mut self.state {
            PathHandleState::Ready(slot) => slot.take(),
            PathHandleState::Pending => None,
        }
    }
}
