//! ECS components owned by the 2D navigation surface.

use acacia_ecs::Component;
use acacia_navigation::agent::{DEFAULT_CARVE_MOVE_THRESHOLD, NavAgentState};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::NavPath2D;

/// A local-space outline for baking an XY navmesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct NavMeshSurface2D {
    /// Which agent types this surface contributes to. Empty means all.
    pub agent_type_ids: SmallVec<[u32; 2]>,
    /// Area override. `None` uses the walkable default.
    pub area_override: Option<u8>,
    /// Whether to include child nodes' geometry.
    pub collect_children: bool,
    pub outline: Vec<Vec2>,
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
#[component(enableable)]
pub struct NavMeshAgent2D {
    pub agent_type_id: u32,
    pub speed: f32,
    pub angular_speed: f32,
    pub acceleration: f32,
    pub stopping_distance: f32,
    pub radius: f32,
    pub avoidance_enabled: bool,
    pub avoidance_priority: u8,
    pub auto_braking: bool,
    #[serde(skip)]
    pub(crate) state: NavAgentState<Vec2>,
}

impl Default for NavMeshAgent2D {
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
            state: NavAgentState::default(),
        }
    }
}

impl NavMeshAgent2D {
    pub fn set_destination(&mut self, target: Vec2) -> bool {
        self.state.set_destination(target)
    }

    pub fn reset_path(&mut self) {
        self.state.reset_path();
    }

    pub fn warp(&mut self, _position: Vec2) {
        self.state.reset_path();
        let _ = self.state.take_pending_move();
    }

    /// Move the agent by a relative 2D offset on the next navigation
    /// integration tick without touching its destination or cached path.
    /// Non-finite deltas are ignored.
    pub fn move_by(&mut self, delta: Vec2) {
        self.state.move_by(delta);
    }

    pub fn destination(&self) -> Option<Vec2> {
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

    pub fn velocity(&self) -> Vec2 {
        self.state.velocity()
    }

    pub fn desired_velocity(&self) -> Vec2 {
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
    Box { half_extents: Vec2 },
    Circle { radius: f32 },
}

impl Default for ObstacleShape2D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vec2::splat(0.5),
        }
    }
}

/// A local-space obstacle for XY navigation and avoidance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct NavMeshObstacle2D {
    pub shape: ObstacleShape2D,
    pub carve: bool,
    pub carve_move_threshold: f32,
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
