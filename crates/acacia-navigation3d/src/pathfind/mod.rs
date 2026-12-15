//! Polygon-corridor search and smoothing over a [`NavMesh3D`], on the base
//! [`acacia_navigation::corridor`] and [`acacia_navigation::funnel`].

pub mod astar;
mod funnel;
mod hierarchical;

use acacia_navigation::corridor::Corridor;
use glam::Vec3;

use crate::NavPath3D;
use crate::nav_mesh::NavMesh3D;

/// Find and smooth a path through the polygon corridor.
pub(crate) fn find_path(
    nav_mesh: &NavMesh3D,
    area_costs: &[f32; acacia_navigation::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> NavPath3D {
    let corridor = find_corridor(nav_mesh, area_costs, start_poly, start, goal_poly, goal);
    if corridor.polygons.is_empty() {
        return NavPath3D::empty();
    }
    funnel::smooth_corridor(nav_mesh, &corridor, start, goal)
}

/// Find a polygon corridor through the hierarchical search layer.
#[doc(hidden)]
pub fn find_corridor(
    nav_mesh: &NavMesh3D,
    area_costs: &[f32; acacia_navigation::area::MAX_AREAS],
    start_poly: u32,
    start: Vec3,
    goal_poly: u32,
    goal: Vec3,
) -> Corridor {
    hierarchical::find_corridor(nav_mesh, area_costs, start_poly, start, goal_poly, goal)
}
