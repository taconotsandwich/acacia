//! ECS components for navigation: `NavMeshSurface3D` (geometry source),
//! `NavMeshAgent3D` (path follower), `NavMeshObstacle3D` (dynamic carver).

use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::bake::AreaModifierShape;
use crate::obstacle::ObstacleShape3D;
use crate::path::NavPath3D;

/// Marks a node's geometry as input for navmesh baking. Surface geometry is
/// collected at bake time and rasterized into the heightfield.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct NavMeshSurface3D {
    /// Which agent types this surface contributes to. Empty = all.
    pub agent_type_ids: SmallVec<[u32; 2]>,
    /// Area override. `None` = use default (Walkable).
    pub area_override: Option<u8>,
    /// Whether to include child nodes' geometry.
    pub collect_children: bool,
}

impl Default for NavMeshSurface3D {
    fn default() -> Self {
        Self {
            agent_type_ids: SmallVec::new(),
            area_override: None,
            collect_children: true,
        }
    }
}

/// Moves an entity along a computed navmesh path. Runtime state fields
/// (`destination`, `path`, `waypoint_index`, `on_off_mesh_link`, `velocity`,
/// `preferred_velocity`, `has_reached`, `current_off_mesh_link`,
/// `path_generation`) are managed by the agent system and not serialized.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct NavMeshAgent3D {
    /// Agent type this agent uses for pathfinding.
    pub agent_type_id: u32,
    /// Movement speed in world units per second.
    pub speed: f32,
    /// Angular speed in radians per second.
    pub angular_speed: f32,
    /// Acceleration in world units per second squared.
    pub acceleration: f32,
    /// Stopping distance from the destination.
    pub stopping_distance: f32,
    /// Runtime agent radius for RVO avoidance and debug-draw overlays. The
    /// bake-time radius (used to erode walls) is set per agent type; this
    /// runtime value can be smaller without invalidating the navmesh.
    pub radius: f32,
    /// Whether the agent participates in RVO avoidance.
    pub avoidance_enabled: bool,
    /// Avoidance priority (0 = highest, 99 = lowest). Higher-priority agents are
    /// avoided more aggressively by lower-priority agents.
    pub avoidance_priority: u8,
    /// Auto-braking: decelerate as the agent approaches the destination.
    pub auto_braking: bool,
    // -- Runtime state (managed by the system, not serialized) --
    /// Current destination. `None` if the agent has no active path.
    #[serde(skip)]
    pub(crate) destination: Option<Vec3>,
    /// Current computed path.
    #[serde(skip)]
    pub(crate) path: NavPath3D,
    /// Index of the next waypoint in the path.
    #[serde(skip)]
    pub(crate) waypoint_index: usize,
    /// Whether the agent is currently on an off-mesh link.
    #[serde(skip)]
    pub(crate) on_off_mesh_link: bool,
    /// Final velocity after RVO avoidance (drives transform integration).
    #[serde(skip)]
    pub(crate) velocity: Vec3,
    /// Path-following steering velocity computed BEFORE RVO mixing.
    #[serde(skip)]
    pub(crate) preferred_velocity: Vec3,
    /// Whether the agent has reached its destination.
    #[serde(skip)]
    pub(crate) has_reached: bool,
    /// Active off-mesh link the agent is currently traversing, if any.
    #[serde(skip)]
    pub(crate) current_off_mesh_link: Option<crate::off_mesh_link::OffMeshLink>,
    /// Navmesh generation observed when the agent's cached `path` was computed.
    /// When the underlying navmesh generation advances (recarve / reload), the
    /// cached path is invalidated automatically on the next agent system tick.
    #[serde(skip)]
    pub(crate) path_generation: u32,
    /// Tiled-navmesh generation observed when the agent's cached `path` was
    /// computed. Only meaningful when a [`crate::TiledNavMesh`] is registered
    /// for this agent's type; ignored otherwise. Starts at `0` (the "never
    /// queried" sentinel) and advances to match
    /// [`crate::TiledNavMesh::generation`] on each successful re-plan. A
    /// mismatch on a subsequent tick (tile loaded/unloaded during traversal)
    /// invalidates the cached path so the next tick recomputes it.
    #[serde(skip)]
    pub(crate) last_tiled_generation: u64,
}

impl Default for NavMeshAgent3D {
    fn default() -> Self {
        Self {
            agent_type_id: 0,
            speed: 3.5,
            angular_speed: 120.0,
            acceleration: 8.0,
            stopping_distance: 0.1,
            radius: 0.5,
            avoidance_enabled: true,
            avoidance_priority: 50,
            auto_braking: true,
            destination: None,
            path: NavPath3D::empty(),
            waypoint_index: 0,
            on_off_mesh_link: false,
            velocity: Vec3::ZERO,
            preferred_velocity: Vec3::ZERO,
            has_reached: false,
            current_off_mesh_link: None,
            path_generation: 0,
            last_tiled_generation: 0,
        }
    }
}

impl NavMeshAgent3D {
    /// Set a new destination. Returns `true` if the destination differs from
    /// the previously requested target (and therefore will be re-pathed on the
    /// next tick) or there was no prior destination. The actual nearest-
    /// navmesh-point projection happens in the agent system; this method only
    /// stores the requested target and resets the cached path.
    pub fn set_destination(&mut self, target: Vec3) -> bool {
        let changed = match self.destination {
            Some(existing) => existing != target,
            None => true,
        };
        if changed {
            self.destination = Some(target);
            self.path = NavPath3D::empty();
            self.waypoint_index = 0;
            self.has_reached = false;
        }
        changed
    }

    /// Cancel any active path. The agent will stop on the next tick. Clears
    /// the cached path, destination, and the `has_reached` flag (so a future
    /// `set_destination` starts fresh).
    pub fn reset_path(&mut self) {
        self.destination = None;
        self.path = NavPath3D::empty();
        self.waypoint_index = 0;
        self.has_reached = false;
        self.velocity = Vec3::ZERO;
        self.preferred_velocity = Vec3::ZERO;
    }

    /// Teleport the agent to a new position and clear its current path.
    /// Authored gameplay code that moves the agent's transform directly
    /// should call this so the cached path is invalidated.
    pub fn warp(&mut self, _position: Vec3) {
        self.path = NavPath3D::empty();
        self.waypoint_index = 0;
        self.destination = None;
        self.on_off_mesh_link = false;
        self.velocity = Vec3::ZERO;
        self.preferred_velocity = Vec3::ZERO;
        self.has_reached = false;
        self.current_off_mesh_link = None;
    }

    /// Mark the current off-mesh link traversal complete. Resumes pathing on
    /// the next agent-system tick.
    pub fn complete_off_mesh_link(&mut self) {
        self.on_off_mesh_link = false;
        self.current_off_mesh_link = None;
    }

    /// Current destination, if any.
    pub fn destination(&self) -> Option<Vec3> {
        self.destination
    }

    /// Current computed path. Empty until the agent system resolves a path
    /// to the active destination.
    pub fn path(&self) -> &NavPath3D {
        &self.path
    }

    /// Whether a computed path is currently available.
    pub fn has_path(&self) -> bool {
        !self.path.is_empty()
    }

    /// Whether the agent is waiting for the navigation system to compute the
    /// path to its active destination.
    pub fn path_pending(&self) -> bool {
        self.destination.is_some() && self.path.is_empty()
    }

    /// Current velocity (output of steering + avoidance).
    pub fn velocity(&self) -> Vec3 {
        self.velocity
    }

    /// Path-following steering velocity computed by the agent system BEFORE
    /// RVO avoidance adjustment. Differs from [`Self::velocity`] only when
    /// RVO is active and modified the velocity to avoid collisions.
    pub fn desired_velocity(&self) -> Vec3 {
        self.preferred_velocity
    }

    /// Whether the agent has finished traveling to its last destination.
    pub fn has_reached_destination(&self) -> bool {
        self.has_reached
    }

    /// Navmesh generation observed when this agent's cached path was last
    /// computed. Compared against
    /// [`crate::resources::NavigationWorld3D::navmesh_generation`] on every
    /// agent system tick; a mismatch invalidates the cached path and forces
    /// a re-plan.
    pub fn path_generation(&self) -> u32 {
        self.path_generation
    }

    /// Tiled-navmesh generation observed when this agent's cached path was
    /// last computed against a registered tiled navmesh. Compared against
    /// [`crate::TiledNavMesh::generation`] on every agent system tick when a
    /// tiled mesh is registered for the agent's type; a mismatch invalidates
    /// the cached path and forces a re-plan. Returns `0` when the agent has
    /// never queried a tiled mesh (the "never queried" sentinel).
    pub fn last_tiled_generation(&self) -> u64 {
        self.last_tiled_generation
    }

    /// Whether the agent is currently paused at an off-mesh link.
    pub fn is_on_off_mesh_link(&self) -> bool {
        self.on_off_mesh_link
    }

    /// The off-mesh link the agent is currently traversing, if any. Populated
    /// by the agent system when the agent reaches a link start; cleared on
    /// [`Self::complete_off_mesh_link`].
    pub fn current_off_mesh_link(&self) -> Option<&crate::off_mesh_link::OffMeshLink> {
        self.current_off_mesh_link.as_ref()
    }

    /// Distance from the next waypoint through the remaining path. Returns
    /// `0.0` when the agent has no active path.
    pub fn remaining_distance(&self) -> f32 {
        let waypoints = self.path.waypoints();
        if waypoints.is_empty() {
            return 0.0;
        }
        let start = self.waypoint_index.min(waypoints.len().saturating_sub(1));
        let mut acc = 0.0_f32;
        for window in waypoints[start..].windows(2) {
            acc += window[0].distance(window[1]);
        }
        acc
    }
}

/// Dynamic obstacle that carves into the runtime navmesh. Carving is
/// debounced by `carve_move_threshold` to avoid per-frame re-triangulation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct NavMeshObstacle3D {
    /// Obstacle shape for carving.
    pub shape: ObstacleShape3D,
    /// Whether carving is enabled. When `false`, the obstacle only
    /// participates in RVO.
    pub carve: bool,
    /// Threshold: obstacle must move more than this distance before re-carving.
    pub carve_move_threshold: f32,
}

impl Default for NavMeshObstacle3D {
    fn default() -> Self {
        Self {
            shape: ObstacleShape3D::default(),
            carve: true,
            carve_move_threshold: 0.1,
        }
    }
}

/// Apply an area type override to a volume of the navmesh at bake time. The
/// editor uses this to mark "road", "mud", or "water" patches without having
/// to author per-triangle area overrides on the source geometry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Component)]
pub struct NavMeshAreaModifier {
    /// Area index applied to navmesh polygons that fall inside the volume.
    pub area: u8,
    /// Shape of the volume.
    pub shape: AreaModifierShape,
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
