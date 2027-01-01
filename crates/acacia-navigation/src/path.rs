//! Computed navigation path shared by 2D and 3D navigation surfaces.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

const GOAL_MATCH_EPS: f32 = 1e-3;

/// Spatial point/vector operations shared between 2D (`Vector2`) and 3D (`Vector3`)
/// navigation paths and agent steering.
pub trait NavPoint: Copy + PartialEq + Default {
    /// Euclidean distance between `self` and `other`.
    fn distance(self, other: Self) -> f32;
    /// Squared Euclidean distance between `self` and `other`.
    fn distance_squared(self, other: Self) -> f32;
    /// Vector addition.
    fn add(self, other: Self) -> Self;
    /// Vector subtraction (`self - other`).
    fn sub(self, other: Self) -> Self;
    /// Scalar multiplication.
    fn scale(self, factor: f32) -> Self;
    /// Euclidean vector length.
    fn length(self) -> f32;
    /// Returns a unit vector in the direction of `self`, or zero when too short.
    fn normalized_or_zero(self) -> Self;
    /// Returns whether every coordinate of `self` is finite.
    fn is_finite(self) -> bool;
    /// Converts `self` into a 3D debug-draw world point (XY -> `(x, y, 0)`).
    fn to_debug_vec3(self) -> Vec3;
    /// Projects `self` onto the 2D RVO avoidance plane.
    fn to_rvo_vec2(self) -> Vec2;
}

impl NavPoint for Vector2 {
    fn distance(self, other: Self) -> f32 {
        Vector2::distance(self, other)
    }

    fn distance_squared(self, other: Self) -> f32 {
        Vector2::distance_squared(self, other)
    }

    fn add(self, other: Self) -> Self {
        self + other
    }

    fn sub(self, other: Self) -> Self {
        self - other
    }

    fn scale(self, factor: f32) -> Self {
        self * factor
    }

    fn length(self) -> f32 {
        Vector2::length(self)
    }

    fn normalized_or_zero(self) -> Self {
        self.to_glam().normalize_or_zero().to_script()
    }

    fn is_finite(self) -> bool {
        Vector2::is_finite(self)
    }

    fn to_debug_vec3(self) -> Vec3 {
        self.to_glam().extend(0.0)
    }

    fn to_rvo_vec2(self) -> Vec2 {
        self.to_glam()
    }
}

impl NavPoint for Vector3 {
    fn distance(self, other: Self) -> f32 {
        Vector3::distance(self, other)
    }

    fn distance_squared(self, other: Self) -> f32 {
        Vector3::distance_squared(self, other)
    }

    fn add(self, other: Self) -> Self {
        self + other
    }

    fn sub(self, other: Self) -> Self {
        self - other
    }

    fn scale(self, factor: f32) -> Self {
        self * factor
    }

    fn length(self) -> f32 {
        Vector3::length(self)
    }

    fn normalized_or_zero(self) -> Self {
        self.to_glam().normalize_or_zero().to_script()
    }

    fn is_finite(self) -> bool {
        Vector3::is_finite(self)
    }

    fn to_debug_vec3(self) -> Vec3 {
        self.to_glam()
    }

    fn to_rvo_vec2(self) -> Vec2 {
        Vec2::new(self.x, self.z)
    }
}

/// An ordered list of waypoints describing a navmesh path, immutable after
/// construction. Only the engine's path search builds one.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavPath<V> {
    waypoints: Vec<V>,
    is_complete: bool,
    total_length: f32,
}

impl<V: NavPoint> NavPath<V> {
    /// Returns an empty path used when no path exists or pathfinding has not
    /// run yet.
    pub fn empty() -> Self {
        Self {
            waypoints: Vec::new(),
            is_complete: false,
            total_length: 0.0,
        }
    }

    /// Constructs a path from waypoints and the requested goal.
    pub(crate) fn from_waypoints(waypoints: Vec<V>, requested_goal: V) -> Self {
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

    /// Constructs a path from raw components for pathfinding implementations.
    pub(crate) fn new(waypoints: Vec<V>, is_complete: bool, total_length: f32) -> Self {
        Self {
            waypoints,
            is_complete,
            total_length,
        }
    }

    /// Returns `true` when this path has no waypoints.
    pub fn is_empty(&self) -> bool {
        self.waypoints.is_empty()
    }

    /// Returns the path's waypoints in order from start to goal.
    pub fn waypoints(&self) -> &[V] {
        &self.waypoints
    }

    /// Returns whether the path reaches the requested goal.
    pub fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Returns total path length in world units.
    pub fn total_length(&self) -> f32 {
        self.total_length
    }
}

fn compute_length<V: NavPoint>(waypoints: &[V]) -> f32 {
    waypoints.windows(2).map(|window| window[0].distance(window[1])).sum()
}

#[cfg(test)]
#[path = "tests/path/mod.rs"]
mod tests;
