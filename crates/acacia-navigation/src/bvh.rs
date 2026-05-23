//! Bounding volume hierarchy used to accelerate navmesh spatial queries
//! (`SamplePosition`, `FindNearestPoly`). Construction and full traversal are
//! filled in by the pathfind fan-out branch; the foundation provides only the
//! data structure and stub query entry points.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// A single node in the BVH. Either an internal node (two children) or a
/// leaf referencing a polygon. The discriminator is the sign of `child_or_leaf`:
/// negative encodes a leaf polygon index; non-negative encodes a child index.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavBvhNode {
    /// Axis-aligned bounding box minimum.
    pub aabb_min: Vec3,
    /// Axis-aligned bounding box maximum.
    pub aabb_max: Vec3,
    /// Either a child index (>= 0) or a polygon leaf index (negative).
    /// Sentinel `i32::MAX` indicates an unused node.
    pub child_or_leaf: i32,
}

/// Bounding volume hierarchy over the navmesh polygons. Used for O(log n)
/// spatial lookups. Foundation provides empty storage; the pathfind branch
/// fills in construction and traversal.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavBvh {
    /// Flat array of BVH nodes. Index 0 is the root when `nodes` is non-empty.
    pub nodes: Vec<NavBvhNode>,
}

impl NavBvh {
    /// Construct an empty BVH.
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Query all polygons whose AABB overlaps the given world-space AABB.
    /// Returns an iterator of polygon indices.
    ///
    /// Foundation stub: returns an empty iterator. The pathfind branch will
    /// implement a proper traversal.
    pub fn query_aabb(&self, _aabb_min: Vec3, _aabb_max: Vec3) -> std::iter::Empty<u32> {
        std::iter::empty()
    }

    /// Query the polygon containing or nearest to the given point.
    ///
    /// Foundation stub: returns `None`. The pathfind branch will implement a
    /// proper traversal.
    pub fn query_point(&self, _point: Vec3) -> Option<u32> {
        None
    }
}
