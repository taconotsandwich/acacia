//! Pathfinding pipeline: hierarchical A* on the cluster portal graph,
//! refined per-cluster with flat A*, then funnel smoothing (SSFA) into
//! world-space waypoints. When the start and goal sit inside the same
//! cluster, the hierarchical layer collapses to flat A* with no overhead.

pub(crate) mod astar;
pub(crate) mod funnel;
pub(crate) mod hierarchical;

use glam::Vec3;

use crate::navmesh::NavMesh;
use crate::path::NavPath3D;

/// An ordered corridor of polygon indices produced by A*. Funnel smoothing
/// converts a corridor into a [`NavPath3D`].
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Corridor {
    /// Polygon indices in traversal order.
    pub polygons: Vec<u32>,
    /// Total graph cost along the corridor.
    pub cost: f32,
}

/// Pathfinding entry point. Dispatches the corridor search through
/// hierarchical A* (which falls back to flat A* on same-cluster queries), then
/// smooths the resulting corridor with the funnel algorithm.
pub(crate) fn find_path(
    navmesh: &NavMesh,
    area_costs: &[f32; crate::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> NavPath3D {
    let corridor = find_corridor(navmesh, area_costs, start_poly, start, goal_poly, goal);
    if corridor.polygons.is_empty() {
        return NavPath3D::empty();
    }
    funnel::smooth_corridor(navmesh, &corridor, start, goal)
}

/// Find a polygon corridor between two polygons. Public to crate so query.rs
/// can use it directly for benchmarking / debugging. Always goes through the
/// hierarchical layer; the layer transparently picks flat A* when there is no
/// hierarchical structure (e.g. empty cluster index) or when start and goal
/// share a cluster.
pub(crate) fn find_corridor(
    navmesh: &NavMesh,
    area_costs: &[f32; crate::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> Corridor {
    hierarchical::find_corridor(navmesh, area_costs, start_poly, start, goal_poly, goal)
}
