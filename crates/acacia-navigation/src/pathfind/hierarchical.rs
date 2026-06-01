//! Hierarchical A* (HPA*) over the cluster portal graph.
//!
//! The high-level idea is the textbook HPA* layering:
//!
//! 1. Start and goal both inside the same cluster -> dispatch flat A* on the
//!    polygon graph. This is the "same-cluster fast path" and incurs zero
//!    abstract-graph overhead.
//! 2. Otherwise: run abstract A* on cluster portals. Each portal is a graph
//!    node; the start position and goal position are synthetic nodes
//!    connected to their respective clusters' portals. Once we have an
//!    ordered sequence of portals, we refine each cluster's segment with
//!    flat A* restricted to that cluster, then concatenate the per-cluster
//!    polygon corridors so the funnel sees one contiguous corridor.
//!
//! The abstract heuristic is straight-line distance to the goal anchor, which
//! is admissible: a real (refined) path cannot be shorter than the Euclidean
//! distance through cluster space because each portal anchor lies on the
//! actual mesh.
//!
//! For deadlocks (no abstract path), [`find_corridor`] returns an empty
//! corridor, matching flat A*'s behavior. The funnel then propagates the empty
//! result up to a [`NavPath::empty`].

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use hashbrown::HashMap;

use super::astar;
use super::Corridor;
use crate::area::MAX_AREAS;
use crate::navmesh::{ClusterId, ClusterPortal, NavMesh, NavMeshPolygon};

/// Debug-only counter: number of times the hierarchical pathfinder took the
/// same-cluster fast path. Always incremented (the cost is one atomic add per
/// call); exposed for integration tests that want to assert the fast path was
/// taken. Use [`reset_counters`] before a test and [`same_cluster_hits`] /
/// [`cross_cluster_hits`] afterwards.
pub(crate) static SAME_CLUSTER_HITS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
/// Debug-only counter: number of times the hierarchical pathfinder took the
/// cross-cluster (abstract A*) path. Companion to [`SAME_CLUSTER_HITS`].
pub(crate) static CROSS_CLUSTER_HITS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Identifier for an abstract A* node. Mapped at runtime to one of the
/// virtual start, virtual goal, or a real portal index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum AbstractNode {
    Start,
    Goal,
    /// Index into `navmesh.cluster_portals()`.
    Portal(u32),
}

/// Top-level hierarchical pathfinder. Returns a polygon corridor that the
/// funnel can consume.
pub(crate) fn find_corridor(
    navmesh: &NavMesh,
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
    // Hand-authored test meshes may not have been routed through the cluster
    // pass yet (e.g. raw `NavMesh::new(0)` with polygons inserted directly).
    // Fall back to flat A* so we still return a sensible corridor.
    if navmesh.cluster_count() == 0 || navmesh.cluster_ids().is_empty() {
        return astar::find_corridor(navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos);
    }

    let start_cluster = navmesh.polygon_cluster(start_poly);
    let goal_cluster = navmesh.polygon_cluster(goal_poly);

    // Same-cluster fast path: dispatch flat A* directly. Note this falls back
    // to flat A* even if `goal_cluster == CLUSTER_NONE` because we have no
    // hierarchical information to exploit.
    if start_cluster == goal_cluster {
        SAME_CLUSTER_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return astar::find_corridor(
            navmesh,
            area_costs,
            start_poly,
            start_pos,
            goal_poly,
            goal_pos,
        );
    }

    CROSS_CLUSTER_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    // Abstract A* over cluster portals.
    let portal_sequence = match abstract_search(
        navmesh,
        area_costs,
        start_cluster,
        start_pos,
        goal_cluster,
        goal_pos,
    ) {
        Some(seq) => seq,
        None => return Corridor::default(),
    };

    // Refine: for each consecutive portal in the abstract path, run flat A*
    // restricted to the cluster traversed between the two portals, and
    // concatenate the polygon corridors.
    refine_corridor(
        navmesh,
        area_costs,
        start_poly,
        start_pos,
        goal_poly,
        goal_pos,
        &portal_sequence,
    )
}

/// Stage 2 of HPA*: A* over the abstract graph (cluster portals).
///
/// Nodes are portals plus a virtual Start (anchored at `start_pos` and inside
/// `start_cluster`) and a virtual Goal (anchored at `goal_pos` and inside
/// `goal_cluster`). Edges connect two nodes when they belong to the same
/// cluster: `Start` is connected to every portal whose `from_cluster ==
/// start_cluster`; `Goal` is reached by every portal whose `to_cluster ==
/// goal_cluster`; and within a cluster, portal `P` connects to portal `Q`
/// when `P.to_cluster == Q.from_cluster`. Edge cost is the Euclidean distance
/// between portal anchors -- admissible for the heuristic because the
/// straight-line distance cannot exceed the actual refined-path distance.
fn abstract_search(
    navmesh: &NavMesh,
    area_costs: &[f32; MAX_AREAS],
    start_cluster: ClusterId,
    start_pos: Vec3,
    goal_cluster: ClusterId,
    goal_pos: Vec3,
) -> Option<Vec<u32>> {
    if start_cluster == ClusterPortal::CLUSTER_NONE || goal_cluster == ClusterPortal::CLUSTER_NONE {
        return None;
    }
    if navmesh.cluster_count() == 0 {
        return None;
    }

    let portals = navmesh.cluster_portals();

    // Precompute area cost gate: a portal is impassable when either side
    // sits on an impassable polygon. Skip it during expansion.
    let portal_passable = |p: &ClusterPortal| -> bool {
        let a = navmesh
            .polygons()
            .get(p.from_polygon as usize)
            .map(|x| x.area as usize)
            .unwrap_or(0);
        let b = navmesh
            .polygons()
            .get(p.to_polygon as usize)
            .map(|x| x.area as usize)
            .unwrap_or(0);
        let ca = if a < MAX_AREAS { area_costs[a] } else { 0.0 };
        let cb = if b < MAX_AREAS { area_costs[b] } else { 0.0 };
        ca > 0.0 && cb > 0.0
    };

    let mut g_score: HashMap<AbstractNode, f32> = HashMap::new();
    let mut came_from: HashMap<AbstractNode, AbstractNode> = HashMap::new();
    let mut open: BinaryHeap<OpenAbstract> = BinaryHeap::new();

    g_score.insert(AbstractNode::Start, 0.0);
    open.push(OpenAbstract {
        f: start_pos.distance(goal_pos),
        g: 0.0,
        node: AbstractNode::Start,
    });

    while let Some(current) = open.pop() {
        // Stale entry: skip if a better g has been recorded since.
        if let Some(&best_g) = g_score.get(&current.node) {
            if current.g > best_g {
                continue;
            }
        }
        if current.node == AbstractNode::Goal {
            return Some(reconstruct(&came_from, current.node));
        }

        // Determine the position and current cluster of `current.node`.
        let (current_pos, current_cluster) = match current.node {
            AbstractNode::Start => (start_pos, start_cluster),
            AbstractNode::Goal => (goal_pos, goal_cluster),
            AbstractNode::Portal(idx) => {
                let p = &portals[idx as usize];
                (p.midpoint, p.to_cluster)
            }
        };

        // Expand: from `current_cluster`, every outgoing portal is reachable
        // in one abstract step. Edge cost is the Euclidean distance between
        // anchors.
        for portal in navmesh.portals_from(current_cluster) {
            if !portal_passable(portal) {
                continue;
            }
            let portal_idx = portal_index(navmesh, portal);
            let neighbor = AbstractNode::Portal(portal_idx);
            let edge = current_pos.distance(portal.midpoint);
            let tentative = current.g + edge;
            let better = match g_score.get(&neighbor) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbor, tentative);
                came_from.insert(neighbor, current.node);
                let h = portal.midpoint.distance(goal_pos);
                open.push(OpenAbstract {
                    f: tentative + h,
                    g: tentative,
                    node: neighbor,
                });
            }
        }

        // Also expand directly to Goal when we are currently in goal_cluster.
        if current_cluster == goal_cluster {
            let edge = current_pos.distance(goal_pos);
            let tentative = current.g + edge;
            let better = match g_score.get(&AbstractNode::Goal) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(AbstractNode::Goal, tentative);
                came_from.insert(AbstractNode::Goal, current.node);
                open.push(OpenAbstract {
                    f: tentative,
                    g: tentative,
                    node: AbstractNode::Goal,
                });
            }
        }
    }

    None
}

/// Compute the index of `portal` inside `navmesh.cluster_portals()`. Portals
/// are stored in the navmesh as a flat slice; we recover the index by pointer
/// arithmetic since the slice is contiguous.
fn portal_index(navmesh: &NavMesh, portal: &ClusterPortal) -> u32 {
    let base = navmesh.cluster_portals().as_ptr();
    let here = portal as *const ClusterPortal;
    // SAFETY: `portal` was obtained by indexing into `navmesh.cluster_portals()`
    // so it lies within the slice. The offset_from result fits in i32 because
    // the cluster portal count fits in u32.
    let off = unsafe { here.offset_from(base) };
    debug_assert!(off >= 0);
    off as u32
}

fn reconstruct(came_from: &HashMap<AbstractNode, AbstractNode>, goal: AbstractNode) -> Vec<u32> {
    // Walk the predecessor chain from Goal back to Start, then reverse. We
    // only record portal indices in the returned sequence (Start/Goal are
    // anchored at the world-space query positions and are reconstructed by
    // the caller).
    let mut chain: Vec<AbstractNode> = Vec::new();
    let mut current = goal;
    loop {
        chain.push(current);
        match came_from.get(&current) {
            Some(&prev) => current = prev,
            None => break,
        }
    }
    chain.reverse();
    chain
        .into_iter()
        .filter_map(|node| match node {
            AbstractNode::Portal(idx) => Some(idx),
            _ => None,
        })
        .collect()
}

/// Stage 3: refine the abstract path into a polygon corridor.
///
/// `portal_sequence` is the ordered list of portal indices the abstract A*
/// chose. For each portal in the chain we:
///
/// 1. Run flat A* from the previous polygon (start poly for the first portal)
///    to the portal's `from_polygon`. The corridor is constrained to the
///    current cluster, which is enforced by treating polygons in other
///    clusters as impassable in the polygon-graph A*.
/// 2. Step across the portal (one extra polygon: `to_polygon`).
/// 3. Continue with the next portal.
///
/// After the last portal we run one final segment from `to_polygon` of the
/// last portal to `goal_poly` inside `goal_cluster`. We then dedupe duplicate
/// consecutive polygon ids (segments share their endpoint with the next
/// segment's start) and return the concatenated corridor.
fn refine_corridor(
    navmesh: &NavMesh,
    area_costs: &[f32; MAX_AREAS],
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
    portal_sequence: &[u32],
) -> Corridor {
    if portal_sequence.is_empty() {
        // The abstract pathfinder reached the goal cluster directly. Fall
        // back to flat A* across the whole mesh (rare; usually means there
        // are no portals on the path).
        return astar::find_corridor(navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos);
    }

    let portals = navmesh.cluster_portals();
    let mut combined: Vec<u32> = Vec::new();
    let mut total_cost: f32 = 0.0;

    let mut seg_start_poly = start_poly;
    let mut seg_start_pos = start_pos;

    for (i, &portal_idx) in portal_sequence.iter().enumerate() {
        let portal = &portals[portal_idx as usize];
        let from_poly = portal.from_polygon;
        let cluster = navmesh.polygon_cluster(seg_start_poly);

        let segment = restricted_a_star(
            navmesh,
            area_costs,
            cluster,
            seg_start_poly,
            seg_start_pos,
            from_poly,
            portal.midpoint,
        );
        if segment.polygons.is_empty() {
            // No flat path within this cluster -- abort the hierarchical
            // search.
            return Corridor::default();
        }
        append_segment(&mut combined, &mut total_cost, &segment);

        // Step across the portal edge: `to_polygon` is in the next cluster.
        // Add it as the next polygon in the corridor.
        let _ = i;
        combined.push(portal.to_polygon);
        // Treat the portal traversal cost as the Euclidean distance to the
        // first vertex of `to_polygon`. Using the centroid keeps the
        // accounting consistent with the flat A* edge cost (which uses
        // centroid distance).
        let to_centroid = astar::polygon_centroid(navmesh, portal.to_polygon);
        total_cost += portal.midpoint.distance(to_centroid);

        seg_start_poly = portal.to_polygon;
        seg_start_pos = portal.midpoint;
    }

    // Final segment from the last portal exit to the goal polygon, restricted
    // to the goal cluster.
    let goal_cluster = navmesh.polygon_cluster(goal_poly);
    let final_segment = restricted_a_star(
        navmesh,
        area_costs,
        goal_cluster,
        seg_start_poly,
        seg_start_pos,
        goal_poly,
        goal_pos,
    );
    if final_segment.polygons.is_empty() {
        return Corridor::default();
    }
    append_segment(&mut combined, &mut total_cost, &final_segment);

    Corridor {
        polygons: combined,
        cost: total_cost,
    }
}

/// Append the polygons of `segment` onto `combined`, deduplicating the join
/// point. Used to splice per-segment corridors together without producing
/// `[..., X, X, ...]` artefacts.
fn append_segment(combined: &mut Vec<u32>, total_cost: &mut f32, segment: &Corridor) {
    if let Some(&last) = combined.last() {
        let first = segment.polygons[0];
        if first == last {
            combined.extend(segment.polygons.iter().skip(1));
        } else {
            combined.extend(segment.polygons.iter().copied());
        }
    } else {
        combined.extend(segment.polygons.iter().copied());
    }
    *total_cost += segment.cost;
}

/// Flat A* restricted to polygons inside `cluster`. Other clusters are treated
/// as impassable during expansion so the corridor cannot leak out.
fn restricted_a_star(
    navmesh: &NavMesh,
    area_costs: &[f32; MAX_AREAS],
    cluster: ClusterId,
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
) -> Corridor {
    // Fast path: same polygon for start and goal -> single-polygon corridor.
    if start_poly == goal_poly {
        return Corridor {
            polygons: vec![start_poly],
            cost: 0.0,
        };
    }

    let polygons = navmesh.polygons();
    if polygons.is_empty() {
        return Corridor::default();
    }
    if (start_poly as usize) >= polygons.len() || (goal_poly as usize) >= polygons.len() {
        return Corridor::default();
    }

    // Restrict the search to polygons inside `cluster`.
    let polygon_in_cluster = |idx: u32| -> bool { navmesh.polygon_cluster(idx) == cluster };

    if !polygon_in_cluster(start_poly) || !polygon_in_cluster(goal_poly) {
        return Corridor::default();
    }
    if cluster == ClusterPortal::CLUSTER_NONE {
        return Corridor::default();
    }

    // Mostly mirrors `astar::find_corridor` but with the cluster filter on
    // neighbor expansion. We don't reuse the implementation directly because
    // we need the restriction and a per-segment anchor for the goal heuristic.
    let goal_centroid = astar::polygon_centroid(navmesh, goal_poly);
    let mut centroids: Vec<Option<Vec3>> = vec![None; polygons.len()];
    centroids[start_poly as usize] = Some(start_pos);
    centroids[goal_poly as usize] = Some(goal_pos);

    let centroid_of = |idx: usize, cache: &mut Vec<Option<Vec3>>| -> Vec3 {
        if let Some(c) = cache[idx] {
            return c;
        }
        let c = astar::polygon_centroid(navmesh, idx as u32);
        cache[idx] = Some(c);
        c
    };

    let mut g_score: HashMap<u32, f32> = HashMap::new();
    let mut came_from: HashMap<u32, u32> = HashMap::new();
    let mut open: BinaryHeap<OpenPoly> = BinaryHeap::new();

    g_score.insert(start_poly, 0.0);
    let h0 = start_pos.distance(goal_centroid);
    open.push(OpenPoly {
        f: h0,
        g: 0.0,
        poly: start_poly,
    });

    while let Some(current) = open.pop() {
        if let Some(&best_g) = g_score.get(&current.poly) {
            if current.g > best_g {
                continue;
            }
        }
        if current.poly == goal_poly {
            return reconstruct_polys(&came_from, current.poly, current.g);
        }
        let polygon = &polygons[current.poly as usize];
        let current_centroid = centroid_of(current.poly as usize, &mut centroids);

        for &neighbor in polygon.neighbors.iter() {
            if neighbor == NavMeshPolygon::SENTINEL {
                continue;
            }
            let neighbor_idx = neighbor as usize;
            if neighbor_idx >= polygons.len() {
                continue;
            }
            if !polygon_in_cluster(neighbor) {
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
            let neighbor_centroid = centroid_of(neighbor_idx, &mut centroids);
            let edge_geom = current_centroid.distance(neighbor_centroid);
            let edge_cost = edge_geom * area_cost;
            let tentative = current.g + edge_cost;
            let better = match g_score.get(&neighbor) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbor, tentative);
                came_from.insert(neighbor, current.poly);
                let h = neighbor_centroid.distance(goal_centroid);
                open.push(OpenPoly {
                    f: tentative + h,
                    g: tentative,
                    poly: neighbor,
                });
            }
        }
    }

    Corridor::default()
}

fn reconstruct_polys(came_from: &HashMap<u32, u32>, goal: u32, cost: f32) -> Corridor {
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

#[derive(Clone, Copy, Debug)]
struct OpenAbstract {
    f: f32,
    g: f32,
    node: AbstractNode,
}

impl PartialEq for OpenAbstract {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f && self.node == other.node
    }
}

impl Eq for OpenAbstract {}

impl Ord for OpenAbstract {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap; invert so smaller f wins.
        let primary = other
            .f
            .partial_cmp(&self.f)
            .unwrap_or(Ordering::Equal);
        // Break ties deterministically.
        primary.then_with(|| {
            let a = abstract_node_key(self.node);
            let b = abstract_node_key(other.node);
            b.cmp(&a)
        })
    }
}

impl PartialOrd for OpenAbstract {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn abstract_node_key(n: AbstractNode) -> u32 {
    match n {
        AbstractNode::Start => 0,
        AbstractNode::Goal => 1,
        AbstractNode::Portal(idx) => 2 + idx,
    }
}

#[derive(Clone, Copy, Debug)]
struct OpenPoly {
    f: f32,
    g: f32,
    poly: u32,
}

impl PartialEq for OpenPoly {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f && self.poly == other.poly
    }
}

impl Eq for OpenPoly {}

impl Ord for OpenPoly {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .partial_cmp(&self.f)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.poly.cmp(&self.poly))
    }
}

impl PartialOrd for OpenPoly {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::{AREA_NOT_WALKABLE, AREA_WALKABLE, COST_NOT_WALKABLE, COST_WALKABLE};
    use crate::navmesh::NavMeshPolygon;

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

    /// Mesh that is forced into two clusters by hand so we exercise the
    /// abstract-search path without depending on the cluster-size heuristic.
    fn two_cluster_mesh() -> NavMesh {
        let mut mesh = NavMesh::new(0);
        mesh.vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 1.0),
        ];
        mesh.polygons = vec![
            make_triangle(
                [0, 1, 2],
                [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
                AREA_WALKABLE,
            ),
            make_triangle(
                [1, 3, 2],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 0],
                AREA_WALKABLE,
            ),
        ];
        mesh.area_ids = vec![AREA_WALKABLE, AREA_WALKABLE];
        // Force two clusters.
        mesh.cluster_ids = vec![0, 1];
        mesh.cluster_count = 2;
        crate::cluster::rebuild_portal_graph_for_test(&mut mesh);
        mesh
    }

    #[test]
    fn finds_two_polygon_corridor_across_clusters() {
        let mesh = two_cluster_mesh();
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
    fn same_polygon_returns_single_polygon_corridor() {
        let mesh = two_cluster_mesh();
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
    }

    #[test]
    fn unreachable_returns_empty() {
        // Two disconnected polys, in different clusters via the natural BFS
        // -- abstract search has no path.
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
                AREA_WALKABLE,
            ),
            make_triangle(
                [3, 4, 5],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                ],
                AREA_WALKABLE,
            ),
        ];
        let area_ids = vec![AREA_WALKABLE; 2];
        let mut mesh = NavMesh::new(0);
        mesh.vertices = vertices;
        mesh.polygons = polys;
        mesh.area_ids = area_ids;
        crate::cluster::rebuild_clusters_and_portals(&mut mesh);
        let costs = default_costs();
        let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 1, Vec3::new(10.5, 0.0, 10.5));
        assert!(corridor.polygons.is_empty());
    }
}
