//! A* search over the navmesh polygon adjacency graph. Foundation stub;
//! filled in by the pathfind fan-out branch.

#![allow(dead_code)] // foundation stub wired by the pathfind branch

use glam::Vec3;

use super::Corridor;
use crate::navmesh::NavMesh;

/// Find a corridor of polygons from `start_poly` to `goal_poly` using A*
/// with an admissible Euclidean heuristic and per-area cost multipliers.
///
/// Foundation stub: returns an empty corridor.
pub(crate) fn find_corridor(
    _navmesh: &NavMesh,
    _area_costs: &[f32; crate::area::MAX_AREAS],
    _start_poly: u32,
    _start_pos: Vec3,
    _goal_poly: u32,
    _goal_pos: Vec3,
) -> Corridor {
    Corridor::default()
}
