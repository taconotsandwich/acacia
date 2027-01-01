//! ECS components for navigation: `NavMeshSurface3D` (geometry source),
//! `NavMeshAgent3D` (path follower), `NavMeshObstacle3D` (dynamic carver).

use acacia_core::Vector3;
use acacia_ecs::Component;
use acacia_navigation::agent::{DEFAULT_CARVE_MOVE_THRESHOLD, NavAgentState};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::component::{NavAgentError, NavObstacleError, avoidance_priority, non_negative};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::NavPath3D;
use crate::bake::AreaModifierShape;
use crate::obstacle::ObstacleShape3D;

/// Marks a node's geometry as input for navmesh baking. Surface geometry is
/// collected at bake time and rasterized into the heightfield.
///
/// Node mesh geometry is collected from `MeshFilter` when the 3D render domain
/// (`acacia-rendering3d`) is present, alongside `Tilemap3D` navigation sources.
/// A dedicated server build without the 3D render domain has no `MeshFilter`
/// and therefore collects no geometry from node meshes.
///
/// Transform motion on a navigation source does not dirty automatic baking
/// while the object moves; it triggers a rebake once its transform has not been
/// written for 30 fixed ticks. Objects that never rest stay in the navmesh
/// where the last bake saw them and belong outside the surface or on a
/// [`NavMeshObstacle3D`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshSurface3D {
    /// Which agent types this surface contributes to. Empty = all.
    pub(crate) agent_type_ids: SmallVec<[NavAgentTypeId; 2]>,
    /// Area override. `None` = use default (Walkable).
    pub(crate) area_override: Option<NavAreaId>,
    /// Whether to include child nodes' geometry.
    pub(crate) collect_children: bool,
}

impl NavMeshSurface3D {
    pub fn agent_type_ids(&self) -> &[NavAgentTypeId] {
        &self.agent_type_ids
    }

    pub fn set_agent_type_ids(&mut self, value: Vec<NavAgentTypeId>) {
        self.agent_type_ids = SmallVec::from_vec(value);
    }

    pub fn with_agent_type_ids(mut self, value: Vec<NavAgentTypeId>) -> Self {
        self.set_agent_type_ids(value);
        self
    }

    pub fn area_override(&self) -> Option<NavAreaId> {
        self.area_override
    }

    pub fn set_area_override(&mut self, value: Option<NavAreaId>) {
        self.area_override = value;
    }

    pub fn with_area_override(mut self, value: Option<NavAreaId>) -> Self {
        self.set_area_override(value);
        self
    }

    pub fn collect_children(&self) -> bool {
        self.collect_children
    }

    pub fn set_collect_children(&mut self, value: bool) {
        self.collect_children = value;
    }

    pub fn with_collect_children(mut self, value: bool) -> Self {
        self.set_collect_children(value);
        self
    }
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
/// (`state`, `on_off_mesh_link`, `current_off_mesh_link`,
/// `last_tiled_generation`) are managed by the agent system and not serialized.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshAgent3D {
    /// Agent type this agent uses for pathfinding.
    pub(crate) agent_type_id: NavAgentTypeId,
    /// Movement speed in world units per second.
    pub(crate) speed: f32,
    /// Angular speed in radians per second.
    pub(crate) angular_speed: f32,
    /// Acceleration in world units per second squared.
    pub(crate) acceleration: f32,
    /// Stopping distance from the destination.
    pub(crate) stopping_distance: f32,
    /// Runtime agent radius for RVO avoidance and debug-draw overlays. The
    /// bake-time radius (used to erode walls) is set per agent type; this
    /// runtime value can be smaller without invalidating the navmesh.
    pub(crate) radius: f32,
    /// Whether the agent participates in RVO avoidance.
    pub(crate) avoidance_enabled: bool,
    /// Avoidance priority (0 = highest, 99 = lowest). Higher-priority agents are
    /// avoided more aggressively by lower-priority agents.
    pub(crate) avoidance_priority: u8,
    /// Auto-braking: decelerate as the agent approaches the destination.
    pub(crate) auto_braking: bool,
    // -- Runtime state (managed by the system, not serialized) --
    #[serde(skip)]
    pub(crate) state: NavAgentState<Vector3>,
    /// Whether the agent is currently on an off-mesh link.
    #[serde(skip)]
    pub(crate) on_off_mesh_link: bool,
    /// Active off-mesh link the agent is currently traversing, if any.
    #[serde(skip)]
    pub(crate) current_off_mesh_link: Option<crate::off_mesh_link::OffMeshLink>,
    /// Tiled-navmesh generation observed when the agent's cached `path` was
    /// computed. Only meaningful when a [`crate::TiledNavMesh`] is registered
    /// for this agent's type; ignored otherwise.
    #[serde(skip)]
    pub(crate) last_tiled_generation: u64,
}

impl Default for NavMeshAgent3D {
    fn default() -> Self {
        Self {
            agent_type_id: NavAgentTypeId::default(),
            speed: 3.5,
            // 120 degrees per second, Unity's NavMeshAgent default.
            angular_speed: 120f32.to_radians(),
            acceleration: 8.0,
            stopping_distance: 0.1,
            radius: 0.5,
            avoidance_enabled: true,
            avoidance_priority: 50,
            auto_braking: true,
            state: NavAgentState::default(),
            on_off_mesh_link: false,
            current_off_mesh_link: None,
            last_tiled_generation: 0,
        }
    }
}

impl NavMeshAgent3D {
    pub fn agent_type_id(&self) -> NavAgentTypeId {
        self.agent_type_id
    }

    pub fn set_agent_type_id(&mut self, value: NavAgentTypeId) {
        self.agent_type_id = value;
    }

    pub fn with_agent_type_id(mut self, value: NavAgentTypeId) -> Self {
        self.set_agent_type_id(value);
        self
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_speed(&mut self, value: f32) -> Result<(), NavAgentError> {
        self.speed = non_negative(value, NavAgentError::InvalidSpeed)?;
        Ok(())
    }

    pub fn with_speed(mut self, value: f32) -> Result<Self, NavAgentError> {
        self.set_speed(value)?;
        Ok(self)
    }

    pub fn angular_speed(&self) -> f32 {
        self.angular_speed
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_angular_speed(&mut self, value: f32) -> Result<(), NavAgentError> {
        self.angular_speed = non_negative(value, NavAgentError::InvalidAngularSpeed)?;
        Ok(())
    }

    pub fn with_angular_speed(mut self, value: f32) -> Result<Self, NavAgentError> {
        self.set_angular_speed(value)?;
        Ok(self)
    }

    pub fn acceleration(&self) -> f32 {
        self.acceleration
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_acceleration(&mut self, value: f32) -> Result<(), NavAgentError> {
        self.acceleration = non_negative(value, NavAgentError::InvalidAcceleration)?;
        Ok(())
    }

    pub fn with_acceleration(mut self, value: f32) -> Result<Self, NavAgentError> {
        self.set_acceleration(value)?;
        Ok(self)
    }

    pub fn stopping_distance(&self) -> f32 {
        self.stopping_distance
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_stopping_distance(&mut self, value: f32) -> Result<(), NavAgentError> {
        self.stopping_distance = non_negative(value, NavAgentError::InvalidStoppingDistance)?;
        Ok(())
    }

    pub fn with_stopping_distance(mut self, value: f32) -> Result<Self, NavAgentError> {
        self.set_stopping_distance(value)?;
        Ok(self)
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_radius(&mut self, value: f32) -> Result<(), NavAgentError> {
        self.radius = non_negative(value, NavAgentError::InvalidRadius)?;
        Ok(())
    }

    pub fn with_radius(mut self, value: f32) -> Result<Self, NavAgentError> {
        self.set_radius(value)?;
        Ok(self)
    }

    pub fn avoidance_enabled(&self) -> bool {
        self.avoidance_enabled
    }

    pub fn set_avoidance_enabled(&mut self, value: bool) {
        self.avoidance_enabled = value;
    }

    pub fn with_avoidance_enabled(mut self, value: bool) -> Self {
        self.set_avoidance_enabled(value);
        self
    }

    pub fn avoidance_priority(&self) -> u8 {
        self.avoidance_priority
    }

    /// Refuses a value above 99. Priority 0 is the highest.
    pub fn set_avoidance_priority(&mut self, value: u8) -> Result<(), NavAgentError> {
        self.avoidance_priority = avoidance_priority(value)?;
        Ok(())
    }

    pub fn with_avoidance_priority(mut self, value: u8) -> Result<Self, NavAgentError> {
        self.set_avoidance_priority(value)?;
        Ok(self)
    }

    pub fn auto_braking(&self) -> bool {
        self.auto_braking
    }

    pub fn set_auto_braking(&mut self, value: bool) {
        self.auto_braking = value;
    }

    pub fn with_auto_braking(mut self, value: bool) -> Self {
        self.set_auto_braking(value);
        self
    }

    /// Set a new destination. Returns `true` if the destination differs from
    /// the previously requested target (and therefore will be re-pathed on the
    /// next tick) or there was no prior destination. The actual nearest-
    /// navmesh-point projection happens in the agent system; this method only
    /// stores the requested target and resets the cached path. Refuses a target
    /// that is not finite.
    pub fn set_destination(&mut self, target: Vector3) -> Result<bool, NavAgentError> {
        self.state.set_destination(target)
    }

    /// Cancel any active path. The agent will stop on the next tick. Clears
    /// the cached path, destination, and the `has_reached` flag (so a future
    /// `set_destination` starts fresh).
    pub fn reset_path(&mut self) {
        self.state.reset_path();
    }

    /// Move the agent by a relative 3D offset on the next navigation
    /// integration tick without touching its destination or cached path.
    /// Refuses an offset that is not finite.
    pub fn move_by(&mut self, delta: Vector3) -> Result<(), NavAgentError> {
        self.state.move_by(delta)
    }

    /// Mark the current off-mesh link traversal complete. Resumes pathing on
    /// the next agent-system tick.
    pub fn complete_off_mesh_link(&mut self) {
        self.on_off_mesh_link = false;
        self.current_off_mesh_link = None;
    }

    /// Current destination, if any.
    pub fn destination(&self) -> Option<Vector3> {
        self.state.destination()
    }

    /// Current computed path. Empty until the agent system resolves a path
    /// to the active destination.
    pub fn path(&self) -> &NavPath3D {
        self.state.path()
    }

    /// Whether a computed path is currently available.
    pub fn has_path(&self) -> bool {
        self.state.has_path()
    }

    /// Whether the agent is waiting for the navigation system to compute the
    /// path to its active destination.
    pub fn path_pending(&self) -> bool {
        self.state.path_pending()
    }

    /// Current velocity (output of steering + avoidance).
    pub fn velocity(&self) -> Vector3 {
        self.state.velocity()
    }

    /// Path-following steering velocity computed by the agent system BEFORE
    /// RVO avoidance adjustment. Differs from [`Self::velocity`] only when
    /// RVO is active and modified the velocity to avoid collisions.
    pub fn desired_velocity(&self) -> Vector3 {
        self.state.desired_velocity()
    }

    /// Whether the agent has finished traveling to its last destination.
    pub fn has_reached_destination(&self) -> bool {
        self.state.has_reached_destination()
    }

    /// Navmesh generation observed when this agent's cached path was last
    /// computed.
    pub fn path_generation(&self) -> u32 {
        self.state.path_generation()
    }

    /// Tiled-navmesh generation observed when this agent's cached path was
    /// last computed against a registered tiled navmesh.
    pub fn last_tiled_generation(&self) -> u64 {
        self.last_tiled_generation
    }

    /// Whether the agent is currently paused at an off-mesh link.
    pub fn is_on_off_mesh_link(&self) -> bool {
        self.on_off_mesh_link
    }

    /// The off-mesh link the agent is currently traversing, if any.
    pub fn current_off_mesh_link(&self) -> Option<&crate::off_mesh_link::OffMeshLink> {
        self.current_off_mesh_link.as_ref()
    }

    /// Distance from the next waypoint through the remaining path. Returns
    /// `0.0` when the agent has no active path.
    pub fn remaining_distance(&self) -> f32 {
        self.state.remaining_distance()
    }
}

/// Dynamic obstacle that carves into the runtime navmesh. Carving is
/// debounced by `carve_move_threshold` to avoid per-frame re-triangulation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshObstacle3D {
    /// Obstacle shape for carving.
    pub(crate) shape: ObstacleShape3D,
    /// Whether carving is enabled. When `false`, the obstacle only
    /// participates in RVO.
    pub(crate) carve: bool,
    /// Threshold: obstacle must move more than this distance before re-carving.
    pub(crate) carve_move_threshold: f32,
}

impl NavMeshObstacle3D {
    pub fn shape(&self) -> &ObstacleShape3D {
        &self.shape
    }

    /// Refuses a shape with a dimension that is not finite and positive.
    pub fn set_shape(&mut self, value: ObstacleShape3D) -> Result<(), NavObstacleError> {
        value.check()?;
        self.shape = value;
        Ok(())
    }

    pub fn with_shape(mut self, value: ObstacleShape3D) -> Result<Self, NavObstacleError> {
        self.set_shape(value)?;
        Ok(self)
    }

    pub fn carve(&self) -> bool {
        self.carve
    }

    pub fn set_carve(&mut self, value: bool) {
        self.carve = value;
    }

    pub fn with_carve(mut self, value: bool) -> Self {
        self.set_carve(value);
        self
    }

    pub fn carve_move_threshold(&self) -> f32 {
        self.carve_move_threshold
    }

    /// Refuses a negative, NaN or infinite value.
    pub fn set_carve_move_threshold(&mut self, value: f32) -> Result<(), NavObstacleError> {
        self.carve_move_threshold = non_negative(value, NavObstacleError::InvalidCarveMoveThreshold)?;
        Ok(())
    }

    pub fn with_carve_move_threshold(mut self, value: f32) -> Result<Self, NavObstacleError> {
        self.set_carve_move_threshold(value)?;
        Ok(self)
    }
}

impl Default for NavMeshObstacle3D {
    fn default() -> Self {
        Self {
            shape: ObstacleShape3D::default(),
            carve: true,
            carve_move_threshold: DEFAULT_CARVE_MOVE_THRESHOLD,
        }
    }
}

/// Apply an area type override to a volume of the navmesh at bake time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
pub struct NavMeshAreaModifier {
    /// Area index applied to navmesh polygons that fall inside the volume.
    pub area: NavAreaId,
    /// Shape of the volume.
    pub shape: AreaModifierShape,
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
