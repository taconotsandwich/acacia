//! ECS components owned by the 2D navigation surface.

use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::path::NavPath2D;

/// Marks 2D node geometry as input for navmesh baking. The runtime maps XY
/// coordinates into the navigation query plane as XZ.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
pub struct NavMeshSurface2D {
    /// Which agent types this surface contributes to. Empty means all.
    pub agent_type_ids: SmallVec<[u32; 2]>,
    /// Area override. `None` uses the walkable default.
    pub area_override: Option<u8>,
    /// Whether to include child nodes' geometry.
    pub collect_children: bool,
}

impl Default for NavMeshSurface2D {
    fn default() -> Self {
        Self {
            agent_type_ids: SmallVec::new(),
            area_override: None,
            collect_children: true,
        }
    }
}

/// 2D path-following agent. Public APIs use XY coordinates; internally the
/// query maps them to the navigation XZ plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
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
    pub(crate) destination: Option<Vec2>,
    #[serde(skip)]
    pub(crate) path: NavPath2D,
    #[serde(skip)]
    pub(crate) waypoint_index: usize,
    #[serde(skip)]
    pub(crate) velocity: Vec2,
    #[serde(skip)]
    pub(crate) preferred_velocity: Vec2,
    #[serde(skip)]
    pub(crate) has_reached: bool,
    #[serde(skip)]
    pub(crate) path_generation: u32,
    #[serde(skip)]
    pub(crate) last_tiled_generation: u64,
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
            destination: None,
            path: NavPath2D::empty(),
            waypoint_index: 0,
            velocity: Vec2::ZERO,
            preferred_velocity: Vec2::ZERO,
            has_reached: false,
            path_generation: 0,
            last_tiled_generation: 0,
        }
    }
}

impl NavMeshAgent2D {
    pub fn set_destination(&mut self, target: Vec2) -> bool {
        let changed = self.destination != Some(target);
        if changed {
            self.destination = Some(target);
            self.path = NavPath2D::empty();
            self.waypoint_index = 0;
            self.has_reached = false;
        }
        changed
    }

    pub fn reset_path(&mut self) {
        self.destination = None;
        self.path = NavPath2D::empty();
        self.waypoint_index = 0;
        self.has_reached = false;
        self.velocity = Vec2::ZERO;
        self.preferred_velocity = Vec2::ZERO;
    }

    pub fn warp(&mut self, _position: Vec2) {
        self.reset_path();
    }

    pub fn destination(&self) -> Option<Vec2> {
        self.destination
    }

    pub fn path(&self) -> &NavPath2D {
        &self.path
    }

    pub fn velocity(&self) -> Vec2 {
        self.velocity
    }

    pub fn desired_velocity(&self) -> Vec2 {
        self.preferred_velocity
    }

    pub fn has_reached_destination(&self) -> bool {
        self.has_reached
    }

    pub fn path_generation(&self) -> u32 {
        self.path_generation
    }

    pub fn last_tiled_generation(&self) -> u64 {
        self.last_tiled_generation
    }

    pub fn remaining_distance(&self) -> f32 {
        let waypoints = self.path.waypoints();
        if waypoints.is_empty() {
            return 0.0;
        }
        let start = self.waypoint_index.min(waypoints.len().saturating_sub(1));
        waypoints[start..]
            .windows(2)
            .map(|window| window[0].distance(window[1]))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_distance_sums_remaining_2d_segments() {
        let agent = NavMeshAgent2D {
            path: NavPath2D::new(
                vec![
                    Vec2::ZERO,
                    Vec2::new(3.0, 0.0),
                    Vec2::new(3.0, 4.0),
                    Vec2::new(6.0, 8.0),
                ],
                true,
                12.0,
            ),
            waypoint_index: 1,
            ..Default::default()
        };

        assert!((agent.remaining_distance() - 9.0).abs() < 1e-5);
    }
}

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

/// Dynamic 2D obstacle that maps XY into the navigation XZ plane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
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
            carve_move_threshold: 0.1,
        }
    }
}
