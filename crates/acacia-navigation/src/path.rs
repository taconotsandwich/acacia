//! Computed navigation path: an ordered list of waypoints from start to goal.
//! Returned from pathfinding queries.

use glam::Vec3;
use serde::{Deserialize, Serialize};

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

    /// Construct a path from raw components. Used internally by the
    /// pathfinder. The caller is responsible for ensuring `total_length`
    /// matches the sum of segment lengths.
    #[allow(dead_code)] // constructed by the pathfind branch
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
}
