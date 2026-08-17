//! Computed navigation path shared by dimension-specific agent surfaces.

use glam::Vec3;
use serde::{Deserialize, Serialize};

const GOAL_MATCH_EPS: f32 = 1e-3;

/// An ordered list of waypoints describing a navmesh path. Immutable after
/// construction.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavPath3D {
    waypoints: Vec<Vec3>,
    is_complete: bool,
    total_length: f32,
}

impl NavPath3D {
    /// Return an empty path. Used when no path exists or pathfinding has not
    /// run yet.
    pub fn empty() -> Self {
        Self {
            waypoints: Vec::new(),
            is_complete: false,
            total_length: 0.0,
        }
    }

    /// Construct a path from waypoints and the requested goal.
    #[doc(hidden)]
    pub fn from_waypoints(waypoints: Vec<Vec3>, requested_goal: Vec3) -> Self {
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

    /// Construct a path from raw components for pathfinding implementations.
    #[doc(hidden)]
    pub fn new(waypoints: Vec<Vec3>, is_complete: bool, total_length: f32) -> Self {
        Self {
            waypoints,
            is_complete,
            total_length,
        }
    }

    /// True when this path has no waypoints.
    pub fn is_empty(&self) -> bool {
        self.waypoints.is_empty()
    }

    /// The path's waypoints, in order from start to goal.
    pub fn waypoints(&self) -> &[Vec3] {
        &self.waypoints
    }

    /// Whether the path reaches the requested goal.
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Total path length in world units.
    pub fn total_length(&self) -> f32 {
        self.total_length
    }
}

fn compute_length(waypoints: &[Vec3]) -> f32 {
    waypoints
        .windows(2)
        .map(|window| window[0].distance(window[1]))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_path_is_empty() {
        let path = NavPath3D::empty();
        assert!(path.is_empty());
    }

    #[test]
    fn empty_path_has_no_waypoints() {
        let path = NavPath3D::empty();
        assert!(path.waypoints().is_empty());
    }

    #[test]
    fn empty_path_total_length_zero() {
        let path = NavPath3D::empty();
        assert!((path.total_length() - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn empty_path_is_not_complete() {
        let path = NavPath3D::empty();
        assert!(!path.is_complete());
    }

    #[test]
    fn from_waypoints_computes_total_length() {
        let points = vec![
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 4.0),
        ];
        let path = NavPath3D::from_waypoints(points.clone(), points[2]);
        assert!((path.total_length() - 7.0).abs() < 1e-5);
    }

    #[test]
    fn from_waypoints_is_complete_when_last_matches_goal() {
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath3D::from_waypoints(points.clone(), points[1]);
        assert!(path.is_complete());
    }

    #[test]
    fn from_waypoints_is_incomplete_when_last_misses_goal() {
        let points = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath3D::from_waypoints(points, Vec3::new(5.0, 0.0, 5.0));
        assert!(!path.is_complete());
    }
}
