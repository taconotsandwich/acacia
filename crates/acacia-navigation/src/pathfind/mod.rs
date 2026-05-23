//! Pathfinding pipeline: A* on the polygon adjacency graph, then funnel
//! smoothing (SSFA) into world-space waypoints.

pub(crate) mod astar;
pub(crate) mod funnel;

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

/// Run A* over the polygon graph between two known polygons, then smooth the
/// corridor into waypoints.
pub(crate) fn find_path(
    navmesh: &NavMesh,
    area_costs: &[f32; crate::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> NavPath {
    let corridor = astar::find_corridor(navmesh, area_costs, start_poly, start, goal_poly, goal);
    if corridor.polygons.is_empty() {
        return NavPath::empty();
    }
    funnel::smooth_corridor(navmesh, &corridor, start, goal)
}
