//! Pathfinding pipeline: hierarchical A* on the cluster portal graph,
//! refined per-cluster with flat A*, then funnel smoothing (SSFA) into
//! world-space waypoints. When the start and goal sit inside the same
//! cluster, the hierarchical layer collapses to flat A* with no overhead.

pub(crate) mod astar;
pub(crate) mod funnel;
pub(crate) mod hierarchical;

use glam::Vec3;

use crate::navmesh::NavMesh;
use crate::path::NavPath;

/// An ordered corridor of polygon indices produced by A*. Funnel smoothing
/// converts a corridor into a [`NavPath`].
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
) -> NavPath {
    let corridor = find_corridor(navmesh, area_costs, start_poly, start, goal_poly, goal);
    if corridor.polygons.is_empty() {
        return NavPath::empty();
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

/// Snapshot of the hierarchical pathfinder's branch counters. Updated atomically
/// on every call to [`find_corridor`]. Used by tests to verify the same-cluster
/// fast path is taken when expected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HpaCounters {
    /// Number of times the hierarchical pathfinder dispatched flat A* because
    /// start and goal shared a cluster.
    pub same_cluster_hits: u64,
    /// Number of times the hierarchical pathfinder ran abstract A* because
    /// start and goal were in different clusters.
    pub cross_cluster_hits: u64,
}

/// Read the current hierarchical pathfinder branch counters.
pub fn hpa_counters() -> HpaCounters {
    HpaCounters {
        same_cluster_hits: hierarchical::SAME_CLUSTER_HITS
            .load(std::sync::atomic::Ordering::Relaxed),
        cross_cluster_hits: hierarchical::CROSS_CLUSTER_HITS
            .load(std::sync::atomic::Ordering::Relaxed),
    }
}

/// Reset the hierarchical pathfinder branch counters to zero. Returns the
/// previous snapshot for convenience.
pub fn reset_hpa_counters() -> HpaCounters {
    let prev = hpa_counters();
    hierarchical::SAME_CLUSTER_HITS.store(0, std::sync::atomic::Ordering::Relaxed);
    hierarchical::CROSS_CLUSTER_HITS.store(0, std::sync::atomic::Ordering::Relaxed);
    prev
}
