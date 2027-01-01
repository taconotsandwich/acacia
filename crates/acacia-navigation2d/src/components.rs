//! ECS components owned by the 2D navigation surface.

use acacia_core::Vector2;
use acacia_ecs::Component;
use acacia_navigation::agent::{DEFAULT_CARVE_MOVE_THRESHOLD, NavAgentState};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::component::{NavAgentError, NavObstacleError, avoidance_priority, non_negative, positive_shape};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::NavPath2D;

/// A local-space outline for baking an XY navmesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshSurface2D {
    /// Which agent types this surface contributes to. Empty means all.
    pub(crate) agent_type_ids: SmallVec<[NavAgentTypeId; 2]>,
    /// Area override. `None` uses the walkable default.
    pub(crate) area_override: Option<NavAreaId>,
    /// Whether to include child nodes' geometry.
    pub(crate) collect_children: bool,
    pub(crate) outline: Vec<Vector2>,
}

impl NavMeshSurface2D {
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

    pub fn outline(&self) -> &[Vector2] {
        &self.outline
    }

    pub fn set_outline(&mut self, value: Vec<Vector2>) {
        self.outline = value;
    }

    pub fn with_outline(mut self, value: Vec<Vector2>) -> Self {
        self.set_outline(value);
        self
    }
}

impl Default for NavMeshSurface2D {
    fn default() -> Self {
        Self {
            agent_type_ids: SmallVec::new(),
            area_override: None,
            collect_children: true,
            outline: Vec::new(),
        }
    }
}

/// 2D path-following agent. Public APIs use XY coordinates; internally the
/// query maps them to the navigation XZ plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshAgent2D {
    pub(crate) agent_type_id: NavAgentTypeId,
    pub(crate) speed: f32,
    pub(crate) angular_speed: f32,
    pub(crate) acceleration: f32,
    pub(crate) stopping_distance: f32,
    pub(crate) radius: f32,
    pub(crate) avoidance_enabled: bool,
    pub(crate) avoidance_priority: u8,
    pub(crate) auto_braking: bool,
    #[serde(skip)]
    pub(crate) state: NavAgentState<Vector2>,
}

impl Default for NavMeshAgent2D {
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
        }
    }
}

impl NavMeshAgent2D {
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

    /// Head for `target`, in world space, and answer whether that is a change.
    /// Refuses a target that is not finite.
    pub fn set_destination(&mut self, target: Vector2) -> Result<bool, NavAgentError> {
        self.state.set_destination(target)
    }

    /// Cancel any active path: the destination, path and speed are cleared.
    pub fn reset_path(&mut self) {
        self.state.reset_path();
    }

    /// Move the agent by a relative 2D offset on the next navigation
    /// integration tick without touching its destination or cached path.
    /// Refuses an offset that is not finite.
    pub fn move_by(&mut self, delta: Vector2) -> Result<(), NavAgentError> {
        self.state.move_by(delta)
    }

    pub fn destination(&self) -> Option<Vector2> {
        self.state.destination()
    }

    pub fn path(&self) -> &NavPath2D {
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

    pub fn velocity(&self) -> Vector2 {
        self.state.velocity()
    }

    pub fn desired_velocity(&self) -> Vector2 {
        self.state.desired_velocity()
    }

    pub fn has_reached_destination(&self) -> bool {
        self.state.has_reached_destination()
    }

    pub fn path_generation(&self) -> u32 {
        self.state.path_generation()
    }

    pub fn remaining_distance(&self) -> f32 {
        self.state.remaining_distance()
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;

/// 2D obstacle shape for navigation carving and RVO avoidance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ObstacleShape2D {
    #[non_exhaustive]
    Box { half_extents: Vector2 },
    #[non_exhaustive]
    Circle { radius: f32 },
}

impl ObstacleShape2D {
    /// A box of `half_extents` along the node's axes.
    pub fn box_shape(half_extents: Vector2) -> Self {
        Self::Box { half_extents }
    }

    /// A circle of `radius` around the node.
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// Whether every dimension is finite and positive.
    pub(crate) fn check(&self) -> Result<(), NavObstacleError> {
        match self {
            Self::Box { half_extents } => positive_shape("half_extents", &[half_extents.x, half_extents.y]),
            Self::Circle { radius } => positive_shape("radius", &[*radius]),
        }
    }
}

impl Default for ObstacleShape2D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vector2::splat(0.5),
        }
    }
}

/// A local-space obstacle for XY navigation and avoidance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct NavMeshObstacle2D {
    pub(crate) shape: ObstacleShape2D,
    pub(crate) carve: bool,
    pub(crate) carve_move_threshold: f32,
}

impl NavMeshObstacle2D {
    pub fn shape(&self) -> &ObstacleShape2D {
        &self.shape
    }

    /// Refuses a shape with a dimension that is not finite and positive.
    pub fn set_shape(&mut self, value: ObstacleShape2D) -> Result<(), NavObstacleError> {
        value.check()?;
        self.shape = value;
        Ok(())
    }

    pub fn with_shape(mut self, value: ObstacleShape2D) -> Result<Self, NavObstacleError> {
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

impl Default for NavMeshObstacle2D {
    fn default() -> Self {
        Self {
            shape: ObstacleShape2D::default(),
            carve: true,
            carve_move_threshold: DEFAULT_CARVE_MOVE_THRESHOLD,
        }
    }
}
