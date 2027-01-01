//! ECS components owned by the 2D navigation surface.

use acacia_core::Vector2;
use acacia_ecs::Component;
use acacia_navigation::agent::{DEFAULT_CARVE_MOVE_THRESHOLD, NavAgentState};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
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

    pub fn set_speed(&mut self, value: f32) {
        self.speed = value;
    }

    pub fn with_speed(mut self, value: f32) -> Self {
        self.set_speed(value);
        self
    }

    pub fn angular_speed(&self) -> f32 {
        self.angular_speed
    }

    pub fn set_angular_speed(&mut self, value: f32) {
        self.angular_speed = value;
    }

    pub fn with_angular_speed(mut self, value: f32) -> Self {
        self.set_angular_speed(value);
        self
    }

    pub fn acceleration(&self) -> f32 {
        self.acceleration
    }

    pub fn set_acceleration(&mut self, value: f32) {
        self.acceleration = value;
    }

    pub fn with_acceleration(mut self, value: f32) -> Self {
        self.set_acceleration(value);
        self
    }

    pub fn stopping_distance(&self) -> f32 {
        self.stopping_distance
    }

    pub fn set_stopping_distance(&mut self, value: f32) {
        self.stopping_distance = value;
    }

    pub fn with_stopping_distance(mut self, value: f32) -> Self {
        self.set_stopping_distance(value);
        self
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    pub fn set_radius(&mut self, value: f32) {
        self.radius = value;
    }

    pub fn with_radius(mut self, value: f32) -> Self {
        self.set_radius(value);
        self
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

    pub fn set_avoidance_priority(&mut self, value: u8) {
        self.avoidance_priority = value;
    }

    pub fn with_avoidance_priority(mut self, value: u8) -> Self {
        self.set_avoidance_priority(value);
        self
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

    pub fn set_destination(&mut self, target: Vector2) -> bool {
        self.state.set_destination(target)
    }

    pub fn reset_path(&mut self) {
        self.state.reset_path();
    }

    pub fn warp(&mut self, _position: Vector2) {
        self.state.reset_path();
        let _ = self.state.take_pending_move();
    }

    /// Move the agent by a relative 2D offset on the next navigation
    /// integration tick without touching its destination or cached path.
    /// Non-finite deltas are ignored.
    pub fn move_by(&mut self, delta: Vector2) {
        self.state.move_by(delta);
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
pub enum ObstacleShape2D {
    Box { half_extents: Vector2 },
    Circle { radius: f32 },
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

    pub fn set_shape(&mut self, value: ObstacleShape2D) {
        self.shape = value;
    }

    pub fn with_shape(mut self, value: ObstacleShape2D) -> Self {
        self.set_shape(value);
        self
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

    pub fn set_carve_move_threshold(&mut self, value: f32) {
        self.carve_move_threshold = value;
    }

    pub fn with_carve_move_threshold(mut self, value: f32) -> Self {
        self.set_carve_move_threshold(value);
        self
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
