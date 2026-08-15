//! Dimension-agnostic polygon-corridor search.

pub mod astar;
mod hierarchical;

use glam::Vec3;

use crate::navmesh::NavMesh;

/// An ordered corridor of polygon indices produced by A*.
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Corridor {
    /// Polygon indices in traversal order.
    pub polygons: Vec<u32>,
    /// Total graph cost along the corridor.
    pub cost: f32,
}

/// Find a polygon corridor through the hierarchical search layer.
#[doc(hidden)]
pub fn find_corridor(
    navmesh: &NavMesh,
    area_costs: &[f32; crate::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> Corridor {
    hierarchical::find_corridor(navmesh, area_costs, start_poly, start, goal_poly, goal)
}
