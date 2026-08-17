use acacia_navigation_core::NavPath3D;
use glam::Vec2;
use serde::{Deserialize, Serialize};

const GOAL_MATCH_EPS: f32 = 1e-3;

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavPath2D {
    waypoints: Vec<Vec2>,
    is_complete: bool,
    total_length: f32,
}

impl NavPath2D {
    pub fn empty() -> Self {
        Self {
            waypoints: Vec::new(),
            is_complete: false,
            total_length: 0.0,
        }
    }

    #[doc(hidden)]
    pub fn from_waypoints(waypoints: Vec<Vec2>, requested_goal: Vec2) -> Self {
        if waypoints.is_empty() {
            return Self::empty();
        }
        let total_length = compute_length(&waypoints);
        let last = *waypoints.last().expect("waypoints is non-empty");
        let is_complete = last.distance_squared(requested_goal) <= GOAL_MATCH_EPS * GOAL_MATCH_EPS;
        Self {
            waypoints,
            is_complete,
            total_length,
        }
    }

    #[doc(hidden)]
    pub fn new(waypoints: Vec<Vec2>, is_complete: bool, total_length: f32) -> Self {
        Self {
            waypoints,
            is_complete,
            total_length,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.waypoints.is_empty()
    }

    pub fn waypoints(&self) -> &[Vec2] {
        &self.waypoints
    }

    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    pub fn total_length(&self) -> f32 {
        self.total_length
    }
}

impl From<NavPath3D> for NavPath2D {
    fn from(path: NavPath3D) -> Self {
        let is_complete = path.is_complete();
        let waypoints = path
            .waypoints()
            .iter()
            .map(|waypoint| Vec2::new(waypoint.x, waypoint.z))
            .collect::<Vec<_>>();
        let total_length = compute_length(&waypoints);
        Self::new(waypoints, is_complete, total_length)
    }
}

fn compute_length(waypoints: &[Vec2]) -> f32 {
    waypoints
        .windows(2)
        .map(|window| window[0].distance(window[1]))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn projects_xz_waypoints_and_recomputes_length() {
        let path = NavPath2D::from(NavPath3D::new(
            vec![Vec3::ZERO, Vec3::new(3.0, 12.0, 4.0)],
            true,
            13.0,
        ));

        assert_eq!(path.waypoints(), &[Vec2::ZERO, Vec2::new(3.0, 4.0)]);
        assert!((path.total_length() - 5.0).abs() < 1e-5);
        assert!(path.is_complete());
    }
}
