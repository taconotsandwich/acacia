//! Pathfinding pipeline: A* on the polygon adjacency graph, then funnel
//! smoothing (SSFA) into world-space waypoints. Foundation stubs; filled in
//! by the pathfind fan-out branch.

#![allow(dead_code)] // foundation stubs wired up by the pathfind branch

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

/// Run A* over the polygon graph, then smooth the corridor into waypoints.
///
/// Foundation stub: returns [`NavPath::empty`]. The pathfind branch will wire
/// up [`astar::find_corridor`] and [`funnel::smooth_corridor`].
pub(crate) fn find_path(
    _navmesh: &NavMesh,
    _area_costs: &[f32; crate::area::MAX_AREAS],
    _start: Vec3,
    _goal: Vec3,
) -> NavPath {
    NavPath::empty()
}
