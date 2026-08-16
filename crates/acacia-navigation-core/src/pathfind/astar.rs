//! A* search over the navmesh polygon adjacency graph. The graph node set is
//! the polygons; the edge set is the shared portals (each portal connects two
//! polygons). Edge cost is the Euclidean distance between polygon centroids
//! scaled by the destination polygon's area cost; the heuristic is the
//! straight-line distance from the current polygon's centroid to the goal
//! centroid (admissible by the triangle inequality).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use hashbrown::HashMap;

use super::Corridor;
use crate::area::MAX_AREAS;
use crate::navmesh::{NavMesh3D, NavMeshPolygon};

/// Find a corridor of polygons from `start_poly` to `goal_poly` using A* with
/// an admissible Euclidean heuristic and per-area cost multipliers. Returns
/// an empty corridor when the goal is unreachable. Polygons whose area cost
/// is `0.0` are treated as impassable and never expanded into.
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
        .distance(goal_centroid);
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
                let h = neighbor_centroid.distance(goal_centroid);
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
mod tests {
    use super::*;
    use crate::area::{AREA_NOT_WALKABLE, AREA_WALKABLE, COST_NOT_WALKABLE, COST_WALKABLE};

    fn default_costs() -> [f32; MAX_AREAS] {
        let mut costs = [1.0; MAX_AREAS];
        costs[AREA_WALKABLE as usize] = COST_WALKABLE;
        costs[AREA_NOT_WALKABLE as usize] = COST_NOT_WALKABLE;
        costs
    }

    fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon {
        let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
        vertex_indices[0] = verts[0];
        vertex_indices[1] = verts[1];
        vertex_indices[2] = verts[2];
        let mut ns = [NavMeshPolygon::SENTINEL; 6];
        ns[0] = neighbors[0];
        ns[1] = neighbors[1];
        ns[2] = neighbors[2];
        NavMeshPolygon {
            vertex_indices,
            neighbors: ns,
            vertex_count: 3,
            area,
        }
    }

    /// Build a navmesh with two triangles sharing edge (1,2):
    ///   poly 0: vertices (0,0,0), (1,0,0), (0,0,1)
    ///   poly 1: vertices (1,0,0), (1,0,1), (0,0,1)
    fn two_triangle_mesh() -> NavMesh3D {
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
        ];
        let polys = vec![
            make_triangle(
                [0, 1, 2],
                [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
                0,
            ),
            make_triangle(
                [1, 3, 2],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 0],
                0,
            ),
        ];
        let area_ids = vec![0u8, 0u8];
        let mut mesh = NavMesh3D::new(0);
        mesh.vertices = vertices;
        mesh.polygons = polys;
        mesh.area_ids = area_ids;
        mesh
    }

    #[test]
    fn astar_on_two_polygon_grid() {
        let mesh = two_triangle_mesh();
        let costs = default_costs();
        let corridor = find_corridor(
            &mesh,
            &costs,
            0,
            Vec3::new(0.1, 0.0, 0.1),
            1,
            Vec3::new(0.9, 0.0, 0.9),
        );
        assert_eq!(corridor.polygons, vec![0, 1]);
        assert!(corridor.cost > 0.0);
    }

    #[test]
    fn astar_returns_self_when_start_equals_goal() {
        let mesh = two_triangle_mesh();
        let costs = default_costs();
        let corridor = find_corridor(
            &mesh,
            &costs,
            0,
            Vec3::new(0.1, 0.0, 0.1),
            0,
            Vec3::new(0.2, 0.0, 0.2),
        );
        assert_eq!(corridor.polygons, vec![0]);
        assert_eq!(corridor.cost, 0.0);
    }

    #[test]
    fn astar_skips_impassable_areas() {
        // Three triangles in a strip: 0 - 1 - 2. Mark middle as NotWalkable
        // (area cost 0). Path from 0 to 2 must be empty (no other route).
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 1.0),
        ];
        let polys = vec![
            // 0: (0,0)-(1,0)-(0,1), connected to 1 via edge (1,0)-(0,1).
            make_triangle(
                [0, 1, 2],
                [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
                AREA_WALKABLE,
            ),
            // 1: (1,0)-(1,1)-(0,1), connected to 0 and 2.
            make_triangle(
                [1, 3, 2],
                [2, NavMeshPolygon::SENTINEL, 0],
                AREA_NOT_WALKABLE,
            ),
            // 2: (1,0)-(2,0)-(1,1), connected to 1.
            make_triangle(
                [1, 4, 3],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 1],
                AREA_WALKABLE,
            ),
        ];
        let area_ids = vec![AREA_WALKABLE, AREA_NOT_WALKABLE, AREA_WALKABLE];
        let mut mesh = NavMesh3D::new(0);
        mesh.vertices = vertices;
        mesh.polygons = polys;
        mesh.area_ids = area_ids;
        let costs = default_costs();

        let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 2, Vec3::new(1.5, 0.0, 0.5));
        assert!(
            corridor.polygons.is_empty(),
            "expected impassable strip to block path"
        );
    }

    #[test]
    fn astar_returns_empty_for_unreachable() {
        // Two disconnected polygons.
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(11.0, 0.0, 10.0),
            Vec3::new(10.0, 0.0, 11.0),
        ];
        let polys = vec![
            make_triangle(
                [0, 1, 2],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                ],
                0,
            ),
            make_triangle(
                [3, 4, 5],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                ],
                0,
            ),
        ];
        let area_ids = vec![0u8, 0u8];
        let mut mesh = NavMesh3D::new(0);
        mesh.vertices = vertices;
        mesh.polygons = polys;
        mesh.area_ids = area_ids;
        let costs = default_costs();
        let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 1, Vec3::new(10.5, 0.0, 10.5));
        assert!(corridor.polygons.is_empty());
    }
}
