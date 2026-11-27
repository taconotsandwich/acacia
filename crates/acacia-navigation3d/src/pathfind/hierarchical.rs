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
//! The abstract heuristic is straight-line distance to the goal anchor scaled
//! by the cheapest positive area cost in the mesh, capped at `1.0`. Every
//! traversable polygon edge is at least that scaled Euclidean distance, so the
//! triangle inequality keeps the estimate admissible even for sub-unit costs.
//!
//! For deadlocks (no abstract path), [`find_corridor`] returns an empty
//! corridor, matching flat A*'s behavior. The funnel then propagates the empty
//! result up to a [`crate::path::NavPath3D::empty`].

mod abstract_search;

use glam::Vec3;

use super::astar;
use crate::navmesh::{ClusterId, ClusterPortal, NavMesh3D, NavMeshPolygon3D};
use acacia_navigation::area::MAX_AREAS;
use acacia_navigation::corridor::Corridor;

/// Top-level hierarchical pathfinder. Returns a polygon corridor that the
/// funnel can consume.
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
    // Hand-authored test meshes may not have been routed through the cluster
    // pass yet (e.g. raw `NavMesh3D::new(0)` with polygons inserted directly).
    // Fall back to flat A* so we still return a sensible corridor.
    if navmesh.cluster_count() == 0 || navmesh.cluster_ids().is_empty() {
        return astar::find_corridor(
            navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos,
        );
    }
    if has_uniform_traversal_cost(polygons, area_costs) {
        return astar::find_corridor(
            navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos,
        );
    }

    let start_cluster = navmesh.polygon_cluster(start_poly);
    let goal_cluster = navmesh.polygon_cluster(goal_poly);

    // Same-cluster fast path: dispatch flat A* directly. Note this falls back
    // to flat A* even if `goal_cluster == CLUSTER_NONE` because we have no
    // hierarchical information to exploit.
    if start_cluster == goal_cluster {
        return astar::find_corridor(
            navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos,
        );
    }

    // Abstract A* over cluster portals.
    let portal_sequence = match abstract_search::find_portal_sequence(
        navmesh,
        area_costs,
        abstract_search::Endpoint::new(start_cluster, start_poly, start_pos),
        abstract_search::Endpoint::new(goal_cluster, goal_poly, goal_pos),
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

fn has_uniform_traversal_cost(
    polygons: &[NavMeshPolygon3D],
    area_costs: &[f32; MAX_AREAS],
) -> bool {
    let mut costs = polygons
        .iter()
        .filter_map(|polygon| area_costs.get(polygon.area as usize))
        .copied()
        .filter(|cost| *cost > 0.0);
    let Some(first) = costs.next() else {
        return false;
    };
    costs.all(|cost| cost == first)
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
    navmesh: &NavMesh3D,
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
        return astar::find_corridor(
            navmesh, area_costs, start_poly, start_pos, goal_poly, goal_pos,
        );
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
        let from_pos = polygon_anchor(
            navmesh, from_poly, start_poly, start_pos, goal_poly, goal_pos,
        );

        let segment = restricted_a_star(
            navmesh,
            area_costs,
            cluster,
            seg_start_poly,
            seg_start_pos,
            from_poly,
            from_pos,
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
        let to_pos = polygon_anchor(
            navmesh,
            portal.to_polygon,
            start_poly,
            start_pos,
            goal_poly,
            goal_pos,
        );
        let to_area = navmesh.polygons()[portal.to_polygon as usize].area as usize;
        total_cost += from_pos.distance(to_pos) * area_costs[to_area];

        seg_start_poly = portal.to_polygon;
        seg_start_pos = to_pos;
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

pub(super) fn polygon_anchor(
    navmesh: &NavMesh3D,
    polygon: u32,
    start_poly: u32,
    start_pos: Vec3,
    goal_poly: u32,
    goal_pos: Vec3,
) -> Vec3 {
    if polygon == start_poly {
        start_pos
    } else if polygon == goal_poly {
        goal_pos
    } else {
        astar::polygon_centroid(navmesh, polygon)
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
    navmesh: &NavMesh3D,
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

    astar::search(
        navmesh,
        area_costs,
        start_poly,
        start_pos,
        goal_poly,
        goal_pos,
        polygon_in_cluster,
    )
}

#[cfg(test)]
#[path = "../tests/pathfind/hierarchical/mod.rs"]
mod tests;
