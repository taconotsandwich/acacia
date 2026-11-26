//! A* over the navmesh polygon adjacency graph, through the base
//! [`acacia_navigation::corridor::find_corridor`]. The graph node set is the
//! polygons; the edge set is the shared portals (each portal connects two
//! polygons). Edge cost is the Euclidean distance between polygon centroids
//! scaled by the destination polygon's area cost. The straight-line heuristic
//! is scaled by the cheapest traversable area cost present in the mesh, capped
//! at `1.0`, so every edge cost respects that lower bound and the triangle
//! inequality makes the heuristic admissible.

use std::cell::Cell;

use acacia_navigation::area::MAX_AREAS;
use acacia_navigation::corridor::{self, Corridor};
use glam::Vec3;

use crate::navmesh::{NavMesh3D, NavMeshPolygon3D};

/// Find a corridor of polygons from `start_poly` to `goal_poly` using A* with
/// per-area cost multipliers. The Euclidean heuristic is made admissible by
/// scaling it by the cheapest traversable area cost present in the mesh,
/// capped at `1.0`. Returns an empty corridor when the goal is unreachable.
/// Polygons whose area cost is `0.0` are treated as impassable and never
/// expanded into.
pub(crate) fn find_corridor(
    navmesh: &NavMesh3D,
    area_costs: &[f32; MAX_AREAS],
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
) -> Corridor {
    let polygons = navmesh.polygons();
    if polygons.is_empty() {
        return Corridor::default();
    }
    let start_idx = start_poly as usize;
    let goal_idx = goal_poly as usize;
    if start_idx >= polygons.len() || goal_idx >= polygons.len() {
        return Corridor::default();
    }

    // Trivial case: start and goal are the same polygon.
    if start_idx == goal_idx {
        return Corridor {
            polygons: vec![start_poly],
            cost: 0.0,
        };
    }

    // Reject impassable start/goal polygons; treat them as unreachable.
    if area_costs[polygons[start_idx].area as usize] <= 0.0
        || area_costs[polygons[goal_idx].area as usize] <= 0.0
    {
        return Corridor::default();
    }

    search(
        navmesh,
        area_costs,
        start_poly,
        start_pos,
        goal_poly,
        goal_pos,
        |_| true,
    )
}

/// A* from `start_poly` to `goal_poly` over the polygons `allowed` admits.
/// The start and goal polygons stand at the query points for edge costs and
/// the heuristic, so the costs reflect where the agent actually is. The
/// caller has checked both polygons are in range and distinct. Returns an
/// empty corridor when the goal is unreachable.
pub(super) fn search(
    navmesh: &NavMesh3D,
    area_costs: &[f32; MAX_AREAS],
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
    allowed: impl Fn(u32) -> bool,
) -> Corridor {
    let polygons = navmesh.polygons();
    let heuristic_scale = heuristic_scale(navmesh, area_costs);
    let goal_centroid = polygon_centroid(navmesh, goal_poly);

    // Centroids are memoized so a polygon reached from several neighbours is
    // averaged once.
    let centroids: Vec<Cell<Option<Vec3>>> = vec![Cell::new(None); polygons.len()];
    centroids[start_poly as usize].set(Some(start_pos));
    centroids[goal_poly as usize].set(Some(goal_pos));
    let centroid = |polygon: u32| -> Vec3 {
        let cached = &centroids[polygon as usize];
        cached.get().unwrap_or_else(|| {
            let c = polygon_centroid(navmesh, polygon);
            cached.set(Some(c));
            c
        })
    };

    let neighbours = |polygon: u32, out: &mut Vec<(u32, f32)>| {
        let from = centroid(polygon);
        for &neighbour in &polygons[polygon as usize].neighbors {
            if neighbour == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let Some(next) = polygons.get(neighbour as usize) else {
                continue;
            };
            if !allowed(neighbour) {
                continue;
            }
            let area_cost = area_costs.get(next.area as usize).copied().unwrap_or(0.0);
            // Impassable: skip.
            if area_cost <= 0.0 {
                continue;
            }
            out.push((neighbour, from.distance(centroid(neighbour)) * area_cost));
        }
    };
    let heuristic = |polygon: u32| centroid(polygon).distance(goal_centroid) * heuristic_scale;

    corridor::find_corridor(start_poly, goal_poly, polygons.len(), neighbours, heuristic)
        .unwrap_or_default()
}

pub(super) fn heuristic_scale(navmesh: &NavMesh3D, area_costs: &[f32; MAX_AREAS]) -> f32 {
    navmesh
        .polygons()
        .iter()
        .filter_map(|polygon| area_costs.get(polygon.area as usize))
        .copied()
        .filter(|cost| *cost > 0.0)
        .fold(1.0_f32, f32::min)
}

/// Compute the centroid of the named polygon by averaging its valid vertices.
#[doc(hidden)]
pub fn polygon_centroid(navmesh: &NavMesh3D, poly_index: u32) -> Vec3 {
    let polygons = navmesh.polygons();
    let vertices = navmesh.vertices();
    let idx = poly_index as usize;
    if idx >= polygons.len() {
        return Vec3::ZERO;
    }
    let poly = &polygons[idx];
    let mut acc = Vec3::ZERO;
    let mut count = 0.0_f32;
    let take = poly.vertex_count.min(6) as usize;
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon3D::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            acc += *v;
            count += 1.0;
        }
    }
    if count > 0.0 { acc / count } else { Vec3::ZERO }
}

#[cfg(test)]
#[path = "../tests/pathfind/astar/mod.rs"]
mod tests;
