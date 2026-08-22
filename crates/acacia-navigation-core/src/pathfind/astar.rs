//! A* search over the navmesh polygon adjacency graph. The graph node set is
//! the polygons; the edge set is the shared portals (each portal connects two
//! polygons). Edge cost is the Euclidean distance between polygon centroids
//! scaled by the destination polygon's area cost. The straight-line heuristic
//! is scaled by the cheapest traversable area cost present in the mesh, capped
//! at `1.0`, so every edge cost respects that lower bound and the triangle
//! inequality makes the heuristic admissible.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use hashbrown::HashMap;

use super::Corridor;
use crate::area::MAX_AREAS;
use crate::navmesh::{NavMesh3D, NavMeshPolygon};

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

    let heuristic_scale = heuristic_scale(navmesh, area_costs);
    let goal_centroid = polygon_centroid(navmesh, goal_poly);

    // Precompute centroids using a memoized lookup to avoid recomputing for the
    // same polygon multiple times during expansion.
    let mut centroids: Vec<Option<Vec3>> = vec![None; polygons.len()];
    centroids[start_idx] = Some(polygon_centroid_with_anchor(navmesh, start_poly, start_pos));
    centroids[goal_idx] = Some(polygon_centroid_with_anchor(navmesh, goal_poly, goal_pos));

    let centroid_of = |idx: usize, cache: &mut Vec<Option<Vec3>>| -> Vec3 {
        if let Some(c) = cache[idx] {
            return c;
        }
        let c = polygon_centroid(navmesh, idx as u32);
        cache[idx] = Some(c);
        c
    };

    // Standard A* with an open set keyed by polygon index.
    let mut g_score: HashMap<u32, f32> = HashMap::new();
    let mut came_from: HashMap<u32, u32> = HashMap::new();
    let mut open: BinaryHeap<OpenNode> = BinaryHeap::new();

    g_score.insert(start_poly, 0.0);
    let h0 = centroids[start_idx]
        .expect("start centroid initialized")
        .distance(goal_centroid)
        * heuristic_scale;
    open.push(OpenNode {
        f: h0,
        g: 0.0,
        poly: start_poly,
    });

    while let Some(current) = open.pop() {
        let current_idx = current.poly as usize;

        // Stale entry: the open set keeps duplicate entries when a node is
        // re-scored with a lower g; skip any whose g no longer matches the
        // canonical value.
        if let Some(&best_g) = g_score.get(&current.poly) {
            if current.g > best_g {
                continue;
            }
        }

        if current.poly == goal_poly {
            return reconstruct_corridor(&came_from, current.poly, current.g);
        }

        let polygon = &polygons[current_idx];
        let current_centroid = centroid_of(current_idx, &mut centroids);

        for &neighbor in polygon.neighbors.iter() {
            if neighbor == NavMeshPolygon::SENTINEL {
                continue;
            }
            let neighbor_idx = neighbor as usize;
            if neighbor_idx >= polygons.len() {
                continue;
            }
            let neighbor_area = polygons[neighbor_idx].area as usize;
            let area_cost = if neighbor_area < MAX_AREAS {
                area_costs[neighbor_area]
            } else {
                0.0
            };
            // Impassable: skip.
            if area_cost <= 0.0 {
                continue;
            }
            let neighbor_centroid = centroid_of(neighbor_idx, &mut centroids);
            let edge_geometric = current_centroid.distance(neighbor_centroid);
            let edge_cost = edge_geometric * area_cost;
            let tentative_g = current.g + edge_cost;

            let better = match g_score.get(&neighbor) {
                Some(&existing) => tentative_g < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbor, tentative_g);
                came_from.insert(neighbor, current.poly);
                let h = neighbor_centroid.distance(goal_centroid) * heuristic_scale;
                open.push(OpenNode {
                    f: tentative_g + h,
                    g: tentative_g,
                    poly: neighbor,
                });
            }
        }
    }

    // Open set exhausted without reaching the goal.
    Corridor::default()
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
        if vi == NavMeshPolygon::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            acc += *v;
            count += 1.0;
        }
    }
    if count > 0.0 {
        acc / count
    } else {
        Vec3::ZERO
    }
}

/// Treat the polygon's centroid as the supplied `anchor` instead of the
/// geometric centroid. Used for the start and goal polygons so the heuristic
/// reflects the actual query points (which may lie far from the centroid).
fn polygon_centroid_with_anchor(navmesh: &NavMesh3D, poly_index: u32, anchor: Vec3) -> Vec3 {
    // For A* edge cost / heuristic we use the anchor; the rest of the
    // algorithm only reads this through the cache so the substitution is
    // transparent. The exact value only changes the heuristic's tightness.
    let _ = navmesh;
    let _ = poly_index;
    anchor
}

fn reconstruct_corridor(came_from: &HashMap<u32, u32>, goal: u32, cost: f32) -> Corridor {
    let mut chain: Vec<u32> = vec![goal];
    let mut current = goal;
    while let Some(&prev) = came_from.get(&current) {
        chain.push(prev);
        current = prev;
    }
    chain.reverse();
    Corridor {
        polygons: chain,
        cost,
    }
}

/// Open-set entry. Ordered by `f` ascending in the priority queue. Stored
/// `g` is the canonical accumulated cost used to recognize stale entries.
#[derive(Clone, Copy, Debug)]
struct OpenNode {
    f: f32,
    g: f32,
    poly: u32,
}

impl PartialEq for OpenNode {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f && self.poly == other.poly
    }
}

impl Eq for OpenNode {}

impl Ord for OpenNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap; invert so smaller f wins. NaN is treated
        // as greater than any finite value (effectively pushed to the bottom).
        other
            .f
            .partial_cmp(&self.f)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.poly.cmp(&self.poly))
    }
}

impl PartialOrd for OpenNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
#[path = "../tests/pathfind/astar/mod.rs"]
mod tests;
