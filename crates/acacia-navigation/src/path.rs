//! Computed navigation path: an ordered list of waypoints from start to goal.
//! Returned from pathfinding queries.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Goal-match epsilon used when determining whether a path's final waypoint
/// actually reaches the requested goal. Chosen larger than the float
/// round-off accumulated by funnel smoothing on a typical level (~tens of
/// meters of total path length) but tight enough that genuine partial paths
/// are detected.
const GOAL_MATCH_EPS: f32 = 1e-3;

/// An ordered list of waypoints describing a navmesh path. Immutable after
/// construction.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavPath {
    /// Smoothed waypoints from start to goal.
    waypoints: Vec<Vec3>,
    /// Whether the path reaches the goal (false if partial).
    is_complete: bool,
    /// Total path length in world units.
    total_length: f32,
}

impl NavPath {
    /// Return an empty path. Used when no path exists or pathfinding has not
    /// run yet.
    pub fn empty() -> Self {
        Self {
            waypoints: Vec::new(),
            is_complete: false,
            total_length: 0.0,
        }
    }

    /// Construct a path from an ordered list of waypoints and the requested
    /// goal. Computes `total_length` from segment lengths and sets
    /// `is_complete` when the final waypoint matches `requested_goal` within a
    /// small epsilon (`1e-3` world units).
    pub(crate) fn from_waypoints(waypoints: Vec<Vec3>, requested_goal: Vec3) -> Self {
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

    /// Construct a path from raw components. Used by tests and the pathfind
    /// pipeline. The caller is responsible for ensuring `total_length`
    /// matches the sum of segment lengths.
    #[allow(dead_code)]
    pub(crate) fn new(waypoints: Vec<Vec3>, is_complete: bool, total_length: f32) -> Self {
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

    /// Whether the path reaches the requested goal (false for partial paths).
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Total path length in world units.
    pub fn total_length(&self) -> f32 {
        self.total_length
    }
}

fn compute_length(waypoints: &[Vec3]) -> f32 {
    let mut acc = 0.0_f32;
    for window in waypoints.windows(2) {
        acc += window[0].distance(window[1]);
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_path_is_empty() {
        let path = NavPath::empty();
        assert!(path.is_empty());
    }

    #[test]
    fn empty_path_has_no_waypoints() {
        let path = NavPath::empty();
        assert!(path.waypoints().is_empty());
    }

    #[test]
    fn empty_path_total_length_zero() {
        let path = NavPath::empty();
        assert!((path.total_length() - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn empty_path_is_not_complete() {
        let path = NavPath::empty();
        assert!(!path.is_complete());
    }

    #[test]
    fn from_waypoints_computes_total_length() {
        let pts = vec![
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 4.0),
        ];
        let path = NavPath::from_waypoints(pts.clone(), pts[2]);
        assert!((path.total_length() - 7.0).abs() < 1e-5);
    }

    #[test]
    fn from_waypoints_is_complete_when_last_matches_goal() {
        let pts = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath::from_waypoints(pts.clone(), Vec3::new(1.0, 0.0, 0.0));
        assert!(path.is_complete());
    }

    #[test]
    fn from_waypoints_is_incomplete_when_last_misses_goal() {
        let pts = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let path = NavPath::from_waypoints(pts, Vec3::new(5.0, 0.0, 5.0));
        assert!(!path.is_complete());
    }
}
