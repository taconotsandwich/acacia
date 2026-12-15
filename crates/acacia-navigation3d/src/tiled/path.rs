use acacia_navigation::area::MAX_AREAS;
use glam::Vec3;
use hashbrown::HashMap;

use crate::NavPath3D;
use crate::nav_mesh::NavMeshPolygon3D;
use crate::pathfind::astar::polygon_centroid;

use super::format::{NavMeshTile, PORTAL_EDGE_EPS, TilePortal};
use super::mesh::TiledNavMesh;
use super::query::TiledPoly;

/// Cross-tile corridor: a flat list of (tile, poly) entries in traversal order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CrossTileCorridor {
    pub(super) polygons: Vec<TiledPoly>,
    cost: f32,
}

/// Resolve the destination polygon of a portal in the neighbor tile. Matches
/// by edge endpoints within [`PORTAL_EDGE_EPS`]. Returns `None` when the
/// neighbor tile is not loaded or no matching edge is found (the latter is
/// a partition consistency error).
fn resolve_portal_destination(tiled: &TiledNavMesh, portal: &TilePortal) -> Option<u32> {
    let neighbor = tiled.tile(portal.to_tile)?;
    let polygons = neighbor.mesh.polygons();
    let vertices = neighbor.mesh.vertices();
    let ea = portal.edge_a;
    let eb = portal.edge_b;
    for (idx, poly) in polygons.iter().enumerate() {
        let take = poly.vertex_count.min(6) as usize;
        for slot in 0..take {
            let v0 = poly.vertex_indices[slot];
            let v1 = poly.vertex_indices[(slot + 1) % take];
            if v0 == NavMeshPolygon3D::SENTINEL || v1 == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let p0 = match vertices.get(v0 as usize) {
                Some(v) => *v,
                None => continue,
            };
            let p1 = match vertices.get(v1 as usize) {
                Some(v) => *v,
                None => continue,
            };
            // Edges are stored CCW on each side, so the matching edge on the
            // neighbor is (p1, p0) reversed. Accept either orientation to
            // tolerate minor inconsistencies.
            if (vec3_close(p0, eb) && vec3_close(p1, ea)) || (vec3_close(p0, ea) && vec3_close(p1, eb)) {
                return Some(idx as u32);
            }
        }
    }
    None
}

fn vec3_close(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() <= PORTAL_EDGE_EPS && (a.y - b.y).abs() <= PORTAL_EDGE_EPS && (a.z - b.z).abs() <= PORTAL_EDGE_EPS
}

/// Cross-tile A*. The open set is keyed by `(tile, poly)`; neighbors come
/// from in-tile polygon links plus resolved portal links if the neighbor
/// tile is loaded. Returns `None` when both endpoints are not reachable
/// across the loaded set.
pub(super) fn cross_tile_corridor(
    tiled: &TiledNavMesh,
    area_costs: &[f32; MAX_AREAS],
    start: TiledPoly,
    start_pos: Vec3,
    goal: TiledPoly,
    goal_pos: Vec3,
) -> Option<CrossTileCorridor> {
    use std::cmp::Ordering;
    use std::collections::BinaryHeap;

    if start == goal {
        return Some(CrossTileCorridor {
            polygons: vec![start],
            cost: 0.0,
        });
    }

    let goal_tile = tiled.tile(goal.tile)?;
    let goal_centroid = polygon_centroid(&goal_tile.mesh, goal.poly);
    let goal_centroid = if goal_centroid == Vec3::ZERO {
        goal_pos
    } else {
        goal_centroid
    };

    #[derive(Clone, Copy, Debug)]
    struct OpenNode {
        f: f32,
        g: f32,
        node: TiledPoly,
    }
    impl PartialEq for OpenNode {
        fn eq(&self, other: &Self) -> bool {
            self.f == other.f && self.node == other.node
        }
    }
    impl Eq for OpenNode {}
    impl Ord for OpenNode {
        fn cmp(&self, other: &Self) -> Ordering {
            other.f.partial_cmp(&self.f).unwrap_or(Ordering::Equal).then_with(|| {
                let a = (self.node.tile.x, self.node.tile.z, self.node.poly);
                let b = (other.node.tile.x, other.node.tile.z, other.node.poly);
                b.cmp(&a)
            })
        }
    }
    impl PartialOrd for OpenNode {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let mut g_score: HashMap<TiledPoly, f32> = HashMap::new();
    let mut came_from: HashMap<TiledPoly, TiledPoly> = HashMap::new();
    let mut open: BinaryHeap<OpenNode> = BinaryHeap::new();

    g_score.insert(start, 0.0);
    open.push(OpenNode {
        f: start_pos.distance(goal_centroid),
        g: 0.0,
        node: start,
    });

    while let Some(current) = open.pop() {
        if let Some(&best_g) = g_score.get(&current.node)
            && current.g > best_g
        {
            continue;
        }
        if current.node == goal {
            return Some(reconstruct_cross_tile(&came_from, goal, current.g));
        }
        let tile = match tiled.tile(current.node.tile) {
            Some(t) => t,
            None => continue,
        };
        let polygons = tile.mesh.polygons();
        if (current.node.poly as usize) >= polygons.len() {
            continue;
        }
        let poly = &polygons[current.node.poly as usize];
        let current_centroid = if current.node == start {
            start_pos
        } else {
            polygon_centroid(&tile.mesh, current.node.poly)
        };

        // In-tile neighbors.
        for &neighbor in poly.neighbors.iter() {
            if neighbor == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let neighbor_idx = neighbor as usize;
            if neighbor_idx >= polygons.len() {
                continue;
            }
            let area_idx = polygons[neighbor_idx].area as usize;
            let area_cost = if area_idx < MAX_AREAS {
                area_costs[area_idx]
            } else {
                0.0
            };
            if area_cost <= 0.0 {
                continue;
            }
            let nbr_centroid = polygon_centroid(&tile.mesh, neighbor);
            let edge_geom = current_centroid.distance(nbr_centroid);
            let edge_cost = edge_geom * area_cost;
            let tentative = current.g + edge_cost;
            let neighbor_node = TiledPoly {
                tile: current.node.tile,
                poly: neighbor,
            };
            let better = match g_score.get(&neighbor_node) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbor_node, tentative);
                came_from.insert(neighbor_node, current.node);
                let h = nbr_centroid.distance(goal_centroid);
                open.push(OpenNode {
                    f: tentative + h,
                    g: tentative,
                    node: neighbor_node,
                });
            }
        }

        // Portal neighbors: every portal originating at the current polygon
        // crosses into a (possibly loaded) neighbor tile.
        for portal in tile.portals.iter().filter(|p| p.from_poly == current.node.poly) {
            let to_poly = match resolve_portal_destination(tiled, portal) {
                Some(p) => p,
                None => continue, // unloaded neighbor or partition error
            };
            let neighbor_tile = match tiled.tile(portal.to_tile) {
                Some(t) => t,
                None => continue,
            };
            let neighbor_area = neighbor_tile
                .mesh
                .polygons()
                .get(to_poly as usize)
                .map(|p| p.area as usize)
                .unwrap_or(0);
            let area_cost = if neighbor_area < MAX_AREAS {
                area_costs[neighbor_area]
            } else {
                0.0
            };
            if area_cost <= 0.0 {
                continue;
            }
            let portal_mid = (portal.edge_a + portal.edge_b) * 0.5;
            let neighbor_centroid = polygon_centroid(&neighbor_tile.mesh, to_poly);
            let edge_geom = current_centroid.distance(portal_mid) + portal_mid.distance(neighbor_centroid);
            let edge_cost = edge_geom * area_cost;
            let tentative = current.g + edge_cost;
            let neighbor_node = TiledPoly {
                tile: portal.to_tile,
                poly: to_poly,
            };
            let better = match g_score.get(&neighbor_node) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbor_node, tentative);
                came_from.insert(neighbor_node, current.node);
                let h = neighbor_centroid.distance(goal_centroid);
                open.push(OpenNode {
                    f: tentative + h,
                    g: tentative,
                    node: neighbor_node,
                });
            }
        }
    }

    None
}

fn reconstruct_cross_tile(came_from: &HashMap<TiledPoly, TiledPoly>, goal: TiledPoly, cost: f32) -> CrossTileCorridor {
    let mut chain: Vec<TiledPoly> = vec![goal];
    let mut current = goal;
    while let Some(&prev) = came_from.get(&current) {
        chain.push(prev);
        current = prev;
    }
    chain.reverse();
    CrossTileCorridor { polygons: chain, cost }
}

/// Funnel-smooth a cross-tile corridor by building a temporary flat
/// representation that concatenates vertices across tiles. The funnel walks
/// the resulting portal list using the same SSFA loop as the single-mesh
/// path.
pub(super) fn smooth_cross_tile_corridor(
    tiled: &TiledNavMesh,
    corridor: &CrossTileCorridor,
    start: Vec3,
    goal: Vec3,
) -> NavPath3D {
    if corridor.polygons.is_empty() {
        return NavPath3D::empty();
    }
    if corridor.polygons.len() == 1 {
        let mut pts = Vec::with_capacity(2);
        pts.push(start);
        if start.distance_squared(goal) > f32::EPSILON {
            pts.push(goal);
        }
        return NavPath3D::from_waypoints(pts, goal);
    }

    // Build the per-step portal list. For consecutive corridor entries
    // (A, B):
    //   * Same tile: locate the shared edge inside the tile's mesh.
    //   * Different tiles: use the tile's portal record matching from_poly =
    //     A.poly && to_tile = B.tile.
    let portals = match build_cross_tile_portals(tiled, corridor, start) {
        Some(p) => p,
        None => {
            // Adjacency missing: fall back to a single straight line.
            return NavPath3D::new(vec![start, goal], false, start.distance(goal));
        }
    };

    cross_tile_funnel_walk(&portals, start, goal)
}

#[derive(Clone, Copy, Debug)]
struct PortalSegment {
    left: Vec3,
    right: Vec3,
}

fn build_cross_tile_portals(
    tiled: &TiledNavMesh,
    corridor: &CrossTileCorridor,
    start: Vec3,
) -> Option<Vec<PortalSegment>> {
    let mut portals: Vec<PortalSegment> = Vec::with_capacity(corridor.polygons.len());
    let mut last_apex = start;

    for window in corridor.polygons.windows(2) {
        let a = window[0];
        let b = window[1];
        let edge = if a.tile == b.tile {
            // Same-tile transition: look up the shared edge.
            let tile = tiled.tile(a.tile)?;
            shared_edge_in_tile(&tile, a.poly, b.poly)?
        } else {
            // Cross-tile transition: read the portal record on tile `a`.
            let tile = tiled.tile(a.tile)?;
            let portal = tile
                .portals
                .iter()
                .find(|p| p.from_poly == a.poly && p.to_tile == b.tile)?;
            (portal.edge_a, portal.edge_b)
        };

        let (p0, p1) = edge;
        let mid = (p0 + p1) * 0.5;
        // Orient so that crossing the funnel from inside polygon A toward
        // polygon B has `left` on the left and `right` on the right. When
        // the apex sits very close to the portal endpoints (degenerate
        // because the previous step landed on or near the edge), the
        // signed-area test is unstable, so fall back to using the direction
        // of travel toward the next polygon's centroid.
        let reference = if (mid - last_apex).length_squared() > 1e-6 {
            mid
        } else if let Some(c) = next_centroid_for_orientation(tiled, b) {
            c
        } else {
            mid
        };
        let dir_x = reference.x - last_apex.x;
        let dir_z = reference.z - last_apex.z;
        // Cross product (dir) x (p0 - last_apex). Positive => p0 is to the
        // left of the travel direction (in screen-XZ with Y up).
        let lx = p0.x - last_apex.x;
        let lz = p0.z - last_apex.z;
        let cross = dir_x * lz - dir_z * lx;
        let (left, right) = if cross > 0.0 { (p0, p1) } else { (p1, p0) };
        portals.push(PortalSegment { left, right });
        last_apex = mid;
    }
    Some(portals)
}

fn next_centroid_for_orientation(tiled: &TiledNavMesh, p: TiledPoly) -> Option<Vec3> {
    let tile = tiled.tile(p.tile)?;
    let c = polygon_centroid(&tile.mesh, p.poly);
    if c == Vec3::ZERO && tile.mesh.polygons().get(p.poly as usize).is_none() {
        None
    } else {
        Some(c)
    }
}

fn shared_edge_in_tile(tile: &NavMeshTile, a: u32, b: u32) -> Option<(Vec3, Vec3)> {
    let polygons = tile.mesh.polygons();
    let vertices = tile.mesh.vertices();
    let pa = polygons.get(a as usize)?;
    let pb = polygons.get(b as usize)?;
    let na = pa.vertex_count.min(6) as usize;
    let nb = pb.vertex_count.min(6) as usize;
    for i in 0..na {
        let v0 = pa.vertex_indices[i];
        let v1 = pa.vertex_indices[(i + 1) % na];
        for j in 0..nb {
            let u0 = pb.vertex_indices[j];
            let u1 = pb.vertex_indices[(j + 1) % nb];
            if (v0 == u1 && v1 == u0) || (v0 == u0 && v1 == u1) {
                let p0 = vertices.get(v0 as usize).copied()?;
                let p1 = vertices.get(v1 as usize).copied()?;
                return Some((p0, p1));
            }
        }
    }
    None
}

fn cross_tile_funnel_walk(portals: &[PortalSegment], start: Vec3, goal: Vec3) -> NavPath3D {
    // Append a synthetic degenerate goal portal so the loop emits the goal.
    let mut all: Vec<PortalSegment> = Vec::with_capacity(portals.len() + 1);
    all.extend_from_slice(portals);
    all.push(PortalSegment {
        left: goal,
        right: goal,
    });

    let mut path: Vec<Vec3> = Vec::with_capacity(all.len() + 2);
    path.push(start);

    let mut apex = start;
    let mut left = all[0].left;
    let mut right = all[0].right;
    #[allow(unused_assignments)]
    let mut apex_index = 0_usize;
    let mut left_index = 0_usize;
    let mut right_index = 0_usize;

    let mut i = 1_usize;
    while i < all.len() {
        let new_left = all[i].left;
        let new_right = all[i].right;

        if triangle_area_2d(apex, right, new_right) <= 0.0 {
            if apex == right || triangle_area_2d(apex, left, new_right) > 0.0 {
                right = new_right;
                right_index = i;
            } else {
                path.push(left);
                apex = left;
                apex_index = left_index;
                left = apex;
                right = apex;
                left_index = apex_index;
                right_index = apex_index;
                i = apex_index + 1;
                continue;
            }
        }

        if triangle_area_2d(apex, left, new_left) >= 0.0 {
            if apex == left || triangle_area_2d(apex, right, new_left) < 0.0 {
                left = new_left;
                left_index = i;
            } else {
                path.push(right);
                apex = right;
                apex_index = right_index;
                left = apex;
                right = apex;
                left_index = apex_index;
                right_index = apex_index;
                i = apex_index + 1;
                continue;
            }
        }

        i += 1;
    }

    if path.last().map(|p| p.distance_squared(goal) > 1e-10).unwrap_or(true) {
        path.push(goal);
    }
    let cleaned = dedupe_close(path);
    NavPath3D::from_waypoints(cleaned, goal)
}

fn dedupe_close(mut pts: Vec<Vec3>) -> Vec<Vec3> {
    if pts.len() < 3 {
        return pts;
    }
    let mut out: Vec<Vec3> = Vec::with_capacity(pts.len());
    out.push(pts.remove(0));
    while pts.len() > 1 {
        let candidate = pts.remove(0);
        if candidate.distance_squared(*out.last().unwrap()) > 1e-10 {
            out.push(candidate);
        }
    }
    out.push(pts.remove(0));
    out
}

fn triangle_area_2d(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let ax = b.x - a.x;
    let ay = b.z - a.z;
    let bx = c.x - a.x;
    let by = c.z - a.z;
    bx * ay - ax * by
}
