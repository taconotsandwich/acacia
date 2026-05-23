//! Thread-safe pathfinding and spatial query engine. Operates on an
//! `Arc<NavMesh>`. Foundation provides stub returns; the pathfind branch fills
//! in A* with funnel smoothing.

use std::sync::Arc;

use glam::Vec3;

use crate::area::MAX_AREAS;
use crate::navmesh::NavMesh;
use crate::path::NavPath;

/// Result of a spatial navmesh query (`SamplePosition`, `Raycast`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshHit {
    /// World-space position on the navmesh.
    pub position: Vec3,
    /// Surface normal at the hit point.
    pub normal: Vec3,
    /// Distance from the query origin.
    pub distance: f32,
    /// Index of the navmesh polygon containing the hit.
    pub polygon_index: u32,
    /// Area type of the hit polygon.
    pub area: u8,
}

impl Default for NavMeshHit {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            distance: 0.0,
            polygon_index: u32::MAX,
            area: 0,
        }
    }
}

/// Result of a navmesh raycast: whether the ray stayed on the navmesh, the
/// farthest point reached, and the surface normal at that point.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshRaycastResult {
    /// Whether the ray reached the end point without leaving the navmesh.
    pub hit: bool,
    /// The farthest point along the ray that is still on the navmesh.
    pub position: Vec3,
    /// Surface normal at the hit point (if the ray left the navmesh).
    pub normal: Vec3,
    /// Distance traveled along the ray.
    pub distance: f32,
}

impl Default for NavMeshRaycastResult {
    fn default() -> Self {
        Self {
            hit: false,
            position: Vec3::ZERO,
            normal: Vec3::Y,
            distance: 0.0,
        }
    }
}

/// Thread-safe pathfinding and spatial query engine. Operates on a shared
/// [`NavMesh`]. Multiple queries can run on the same navmesh concurrently.
pub struct NavMeshQuery {
    navmesh: Arc<NavMesh>,
    /// Area cost table. Index = area id, value = cost multiplier.
    area_costs: [f32; MAX_AREAS],
}

impl NavMeshQuery {
    /// Construct a query engine over the given navmesh. Initializes the area
    /// cost table from the built-in defaults (Walkable=1.0, NotWalkable=0.0,
    /// Jump=2.0; everything else 1.0).
    pub fn new(navmesh: Arc<NavMesh>) -> Self {
        let mut area_costs = [1.0; MAX_AREAS];
        area_costs[crate::area::AREA_WALKABLE as usize] = crate::area::COST_WALKABLE;
        area_costs[crate::area::AREA_NOT_WALKABLE as usize] = crate::area::COST_NOT_WALKABLE;
        area_costs[crate::area::AREA_JUMP as usize] = crate::area::COST_JUMP;
        Self {
            navmesh,
            area_costs,
        }
    }

    /// Set the traversal cost for an area. Cost of 0.0 makes the area
    /// impassable. Out-of-range indices are ignored.
    pub fn set_area_cost(&mut self, area: u8, cost: f32) {
        let idx = area as usize;
        if idx < MAX_AREAS {
            self.area_costs[idx] = cost;
        }
    }

    /// Return the current cost for the given area.
    pub fn area_cost(&self, area: u8) -> f32 {
        let idx = area as usize;
        if idx < MAX_AREAS {
            self.area_costs[idx]
        } else {
            0.0
        }
    }

    /// Access the underlying baked navmesh.
    pub fn navmesh(&self) -> &Arc<NavMesh> {
        &self.navmesh
    }

    /// Find the shortest path from `start` to `goal`.
    ///
    /// Foundation stub: returns [`NavPath::empty`]. The pathfind branch will
    /// implement A* with funnel smoothing.
    pub fn find_path(&self, _start: Vec3, _goal: Vec3) -> NavPath {
        NavPath::empty()
    }

    /// Find the nearest point on the navmesh to `pos`. Returns `None` if no
    /// point is within `max_distance`.
    ///
    /// Foundation stub: returns `None`.
    pub fn sample_position(&self, _pos: Vec3, _max_distance: f32) -> Option<NavMeshHit> {
        None
    }

    /// Test whether a straight-line path between two points stays on the
    /// navmesh. The result reports the farthest reachable point.
    ///
    /// Foundation stub: returns a default (no-hit) result.
    pub fn raycast(&self, _start: Vec3, _end: Vec3) -> NavMeshRaycastResult {
        NavMeshRaycastResult::default()
    }

    /// Test whether `goal` is reachable from `start`. Cheaper than full
    /// pathfinding (flood fill on the polygon graph).
    ///
    /// Foundation stub: returns `false`.
    pub fn is_reachable(&self, _start: Vec3, _goal: Vec3) -> bool {
        false
    }

    /// Find the nearest polygon to `pos`. Used internally; exposed for
    /// advanced use.
    ///
    /// Foundation stub: returns `None`.
    pub fn find_nearest_poly(&self, _pos: Vec3, _extents: Vec3) -> Option<(u32, Vec3)> {
        None
    }
}
