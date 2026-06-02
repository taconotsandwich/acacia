//! Hierarchical-pathfinding cluster index. Groups polygons into clusters of
//! ~64-256 polygons via BFS over the polygon adjacency graph and emits the
//! portal records used by `pathfind::hierarchical`.
//!
//! The pass runs after polygon meshing and before the navmesh is sealed,
//! taking only the polygon adjacency information already present on
//! [`NavMeshPolygon`]. We deliberately avoid reusing the heightfield region
//! ids: `bake/region.rs` partitions cells and `bake/mesh.rs` merges
//! triangles greedily, so the region tag is lost by the time the polygon
//! mesh is built. Re-running a BFS on the final polygon graph keeps the
//! clustering independent of the upstream voxel partition and applies
//! uniformly to hand-authored meshes too (e.g. through
//! [`NavMesh::set_for_test`]).
//!
//! ## Algorithm
//!
//! 1. Seed BFS at the lowest unassigned polygon index. Walk neighbors until
//!    the cluster hits [`TARGET_CLUSTER_SIZE`] polygons or runs out of
//!    same-area neighbors (impassable area boundaries break clusters).
//! 2. After clustering completes, merge any cluster smaller than
//!    [`MIN_CLUSTER_SIZE`] into the adjacent cluster with the most boundary
//!    edges. This keeps the cluster count low for trivial meshes (one
//!    cluster for a tiny mesh) without forcing the merge for healthy mid-size
//!    clusters.
//! 3. Walk the polygon adjacency once more; whenever two adjacent polygons
//!    sit in different clusters, emit a directed portal record (both
//!    directions). The portal's anchor is the midpoint of the shared edge so
//!    the heuristic in `pathfind::hierarchical` stays admissible.
//!
//! Cluster sizing target is chosen to keep the abstract A* fan-out small
//! (clusters >= 64 polygons keep portal counts modest) while keeping the
//! per-cluster A* working set bounded (clusters <= 256 polygons bound the
//! refine cost). On very small meshes the count falls below 64 by design --
//! tiny meshes degenerate to one cluster, which is exactly the same-cluster
//! fast-path the hierarchical pathfinder takes.

use glam::Vec3;
use hashbrown::HashMap;

use crate::navmesh::{ClusterId, ClusterPortal, NavMesh, NavMeshPolygon};

/// Target maximum cluster size in polygons. BFS stops growing a cluster once
/// it reaches this many polygons even if more neighbors are available.
pub(crate) const TARGET_CLUSTER_SIZE: usize = 128;

/// Minimum cluster size in polygons. Clusters smaller than this are merged
/// into the adjacent cluster with the most boundary edges (after the initial
/// BFS pass). The merge is skipped when the entire mesh fits in one cluster
/// or when the small cluster has no neighbors.
pub(crate) const MIN_CLUSTER_SIZE: usize = 32;

/// Rebuild the cluster id table and portal graph on `navmesh`. Idempotent:
/// existing cluster data is overwritten. Used both by the bake pipeline and
/// by [`NavMesh::set_for_test`] / [`NavMesh::from_baked`] so the
/// hierarchical pathfinder always has a usable index.
pub(crate) fn rebuild_clusters_and_portals(navmesh: &mut NavMesh) {
    let n = navmesh.polygons.len();
    navmesh.cluster_ids = vec![ClusterPortal::CLUSTER_NONE; n];
    navmesh.cluster_portals.clear();
    navmesh.cluster_portal_offsets = vec![0];
    navmesh.cluster_count = 0;

    if n == 0 {
        return;
    }

    let cluster_count = assign_clusters(navmesh);
    if cluster_count == 0 {
        // Pathological: every polygon is degenerate. Leave the field empty.
        return;
    }
    let cluster_count = merge_small_clusters(navmesh, cluster_count);
    navmesh.cluster_count = cluster_count as u32;
    build_portal_graph(navmesh);
}

/// Phase 1: BFS over polygon adjacency, capping each cluster at
/// [`TARGET_CLUSTER_SIZE`] polygons. Returns the number of clusters allocated.
fn assign_clusters(navmesh: &mut NavMesh) -> usize {
    let n = navmesh.polygons.len();
    let mut next_id: ClusterId = 0;
    let mut queue: Vec<u32> = Vec::with_capacity(TARGET_CLUSTER_SIZE);

    // Snapshot adjacency by value: BFS mutates only `navmesh.cluster_ids`.
    // Building the adjacency view from the slice means the borrow checker is
    // happy when we read polygons and write cluster_ids in the same loop.
    for seed in 0..n {
        if navmesh.cluster_ids[seed] != ClusterPortal::CLUSTER_NONE {
            continue;
        }
        let id = next_id;
        next_id = next_id
            .checked_add(1)
            .expect("cluster id overflow (more than 65534 clusters)");

        navmesh.cluster_ids[seed] = id;
        queue.clear();
        queue.push(seed as u32);
        let seed_area = navmesh.polygons[seed].area;
        let mut size = 1usize;
        let mut head = 0usize;

        while head < queue.len() && size < TARGET_CLUSTER_SIZE {
            let idx = queue[head] as usize;
            head += 1;
            let poly = &navmesh.polygons[idx];
            for &neighbor in poly.neighbors.iter() {
                if neighbor == NavMeshPolygon::SENTINEL {
                    continue;
                }
                let ni = neighbor as usize;
                if ni >= n {
                    continue;
                }
                if navmesh.cluster_ids[ni] != ClusterPortal::CLUSTER_NONE {
                    continue;
                }
                // Break clusters at area boundaries so an `AREA_NOT_WALKABLE`
                // (or other distinctly-typed) island never absorbs a normal
                // walkable polygon. This makes the cluster boundary line up
                // with semantic obstacles the funnel must already respect.
                if navmesh.polygons[ni].area != seed_area {
                    continue;
                }
                navmesh.cluster_ids[ni] = id;
                queue.push(neighbor);
                size += 1;
                if size >= TARGET_CLUSTER_SIZE {
                    break;
                }
            }
        }
    }
    next_id as usize
}

/// Phase 2: merge clusters with fewer than [`MIN_CLUSTER_SIZE`] polygons into
/// the neighbor with the most boundary edges. The merge is skipped when the
/// entire mesh already fits in one cluster (small meshes stay as one cluster
/// rather than getting split apart by the BFS cap).
///
/// Returns the new cluster count after compaction.
fn merge_small_clusters(navmesh: &mut NavMesh, mut cluster_count: usize) -> usize {
    if cluster_count <= 1 {
        return cluster_count;
    }
    let n = navmesh.polygons.len();

    // Bound iteration by `cluster_count` so a pathological merge graph (every
    // cluster is small and isolated) cannot loop forever. Each successful
    // merge strictly decreases the count.
    for _ in 0..cluster_count {
        // Per-cluster polygon count.
        let mut sizes: Vec<usize> = vec![0; cluster_count];
        for &c in &navmesh.cluster_ids {
            if c == ClusterPortal::CLUSTER_NONE {
                continue;
            }
            sizes[c as usize] += 1;
        }

        // Look for the smallest cluster that has at least one cross-cluster
        // neighbor and is below the merge threshold. Skip isolated clusters
        // (no neighbors) so they survive untouched.
        let mut best: Option<(ClusterId, usize, ClusterId)> = None; // (small, size, target)
        for (id, &size) in sizes.iter().enumerate() {
            if size == 0 || size >= MIN_CLUSTER_SIZE {
                continue;
            }
            let small_id = id as ClusterId;
            let mut neighbor_weight: HashMap<ClusterId, u32> = HashMap::new();
            for p_idx in 0..n {
                if navmesh.cluster_ids[p_idx] != small_id {
                    continue;
                }
                let poly = &navmesh.polygons[p_idx];
                for &neighbor in poly.neighbors.iter() {
                    if neighbor == NavMeshPolygon::SENTINEL {
                        continue;
                    }
                    let ni = neighbor as usize;
                    if ni >= n {
                        continue;
                    }
                    let nc = navmesh.cluster_ids[ni];
                    if nc == ClusterPortal::CLUSTER_NONE || nc == small_id {
                        continue;
                    }
                    *neighbor_weight.entry(nc).or_insert(0) += 1;
                }
            }
            let target = neighbor_weight
                .iter()
                .max_by_key(|(_, &w)| w)
                .map(|(&id, _)| id);
            if let Some(t) = target {
                match best {
                    Some((_, best_size, _)) if best_size <= size => {}
                    _ => best = Some((small_id, size, t)),
                }
            }
        }

        let (small_id, _, target) = match best {
            Some(b) => b,
            None => return cluster_count, // No mergable cluster left.
        };

        for c in navmesh.cluster_ids.iter_mut() {
            if *c == small_id {
                *c = target;
            }
        }
        compact_cluster_ids(navmesh);
        cluster_count -= 1;
        if cluster_count <= 1 {
            return cluster_count;
        }
    }
    cluster_count
}

/// Rewrite cluster ids so the set of distinct ids is `0..k` for some `k`.
fn compact_cluster_ids(navmesh: &mut NavMesh) {
    let max_id = navmesh
        .cluster_ids
        .iter()
        .filter(|&&c| c != ClusterPortal::CLUSTER_NONE)
        .max()
        .copied()
        .unwrap_or(0);
    let mut remap: Vec<ClusterId> = vec![ClusterPortal::CLUSTER_NONE; (max_id as usize) + 1];
    let mut next: ClusterId = 0;
    for &c in &navmesh.cluster_ids {
        if c == ClusterPortal::CLUSTER_NONE {
            continue;
        }
        if remap[c as usize] == ClusterPortal::CLUSTER_NONE {
            remap[c as usize] = next;
            next = next.checked_add(1).expect("cluster id overflow");
        }
    }
    for c in navmesh.cluster_ids.iter_mut() {
        if *c != ClusterPortal::CLUSTER_NONE {
            *c = remap[*c as usize];
        }
    }
}

/// Test-only entry point: rebuild only the portal graph against the current
/// `cluster_ids` / `cluster_count` fields. Used by hierarchical pathfinder
/// tests that force a specific cluster partition by hand.
#[cfg(test)]
pub(crate) fn rebuild_portal_graph_for_test(navmesh: &mut NavMesh) {
    navmesh.cluster_portals.clear();
    navmesh.cluster_portal_offsets = vec![0];
    if navmesh.cluster_count == 0 {
        return;
    }
    build_portal_graph(navmesh);
}

/// Phase 3: scan polygon adjacency, emit one directed portal record per
/// boundary edge (both directions). The midpoint is computed from the shared
/// edge vertices and used as the portal anchor.
fn build_portal_graph(navmesh: &mut NavMesh) {
    let n = navmesh.polygons.len();
    let cluster_count = navmesh.cluster_count as usize;
    let mut bucket: Vec<Vec<ClusterPortal>> = vec![Vec::new(); cluster_count];

    for idx in 0..n {
        let poly = &navmesh.polygons[idx];
        let from_cluster = navmesh.cluster_ids[idx];
        if from_cluster == ClusterPortal::CLUSTER_NONE {
            continue;
        }
        let na = poly.vertex_count as usize;
        for e in 0..na {
            let neighbor = poly.neighbors[e];
            if neighbor == NavMeshPolygon::SENTINEL {
                continue;
            }
            let ni = neighbor as usize;
            if ni >= n {
                continue;
            }
            let to_cluster = navmesh.cluster_ids[ni];
            if to_cluster == ClusterPortal::CLUSTER_NONE || to_cluster == from_cluster {
                continue;
            }
            let v0 = poly.vertex_indices[e];
            let v1 = poly.vertex_indices[(e + 1) % na];
            let p0 = navmesh
                .vertices
                .get(v0 as usize)
                .copied()
                .unwrap_or(Vec3::ZERO);
            let p1 = navmesh
                .vertices
                .get(v1 as usize)
                .copied()
                .unwrap_or(Vec3::ZERO);
            let midpoint = (p0 + p1) * 0.5;
            bucket[from_cluster as usize].push(ClusterPortal {
                from_cluster,
                to_cluster,
                from_polygon: idx as u32,
                to_polygon: neighbor,
                midpoint,
            });
        }
    }

    // Concatenate buckets into a single CSR-style vector.
    let mut offsets: Vec<u32> = Vec::with_capacity(cluster_count + 1);
    offsets.push(0);
    let mut flat: Vec<ClusterPortal> = Vec::new();
    for portals in bucket {
        flat.extend(portals);
        offsets.push(flat.len() as u32);
    }
    navmesh.cluster_portals = flat;
    navmesh.cluster_portal_offsets = offsets;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::AREA_WALKABLE;
    use crate::navmesh::NavMeshPolygon;

    fn make_triangle(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon {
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
            area: AREA_WALKABLE,
        }
    }

    /// Two triangles sharing an edge produce one cluster and no portals.
    #[test]
    fn two_polys_share_cluster_no_portals() {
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
            ),
            make_triangle(
                [1, 3, 2],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 0],
            ),
        ];
        mesh.area_ids = vec![AREA_WALKABLE, AREA_WALKABLE];
        rebuild_clusters_and_portals(&mut mesh);
        assert_eq!(mesh.cluster_count, 1);
        assert_eq!(mesh.cluster_ids, vec![0, 0]);
        assert!(mesh.cluster_portals.is_empty());
    }

    /// Disconnected polys live in different clusters. No portals because they
    /// share no edges.
    #[test]
    fn disconnected_polys_get_separate_clusters() {
        let mut mesh = NavMesh::new(0);
        mesh.vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(11.0, 0.0, 10.0),
            Vec3::new(10.0, 0.0, 11.0),
        ];
        mesh.polygons = vec![
            make_triangle(
                [0, 1, 2],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                ],
            ),
            make_triangle(
                [3, 4, 5],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                ],
            ),
        ];
        mesh.area_ids = vec![AREA_WALKABLE; 2];
        rebuild_clusters_and_portals(&mut mesh);
        // Tiny mesh: merge_small_clusters leaves isolated single clusters
        // alone (they have no neighbors to merge into), so we still see two
        // clusters.
        assert_eq!(mesh.cluster_count, 2);
        assert_eq!(mesh.cluster_ids.len(), 2);
        // Both polygons land in different clusters.
        assert_ne!(mesh.cluster_ids[0], mesh.cluster_ids[1]);
        // No portals because the polygons share no edge.
        assert!(mesh.cluster_portals.is_empty());
    }

    /// Two clusters joined by a single shared edge: portal graph has one
    /// portal in each direction.
    #[test]
    fn forced_two_cluster_partition_emits_portals_both_ways() {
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
            ),
            make_triangle(
                [1, 3, 2],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 0],
            ),
        ];
        mesh.area_ids = vec![AREA_WALKABLE; 2];
        // Force two clusters manually instead of going through the BFS.
        mesh.cluster_ids = vec![0, 1];
        mesh.cluster_count = 2;
        build_portal_graph(&mut mesh);
        assert_eq!(mesh.cluster_portals.len(), 2);
        // Each portal references the correct polygons / midpoint.
        for portal in &mesh.cluster_portals {
            assert!(portal.from_cluster != portal.to_cluster);
            assert!(portal.midpoint.distance(Vec3::new(0.5, 0.0, 0.5)) < 1e-5);
        }
        // portals_from returns the right slice.
        mesh.cluster_portal_offsets = vec![0, 1, 2];
        let from0 = mesh.portals_from(0);
        let from1 = mesh.portals_from(1);
        assert_eq!(from0.len(), 1);
        assert_eq!(from1.len(), 1);
        assert_eq!(from0[0].from_cluster, 0);
        assert_eq!(from0[0].to_cluster, 1);
        assert_eq!(from1[0].from_cluster, 1);
        assert_eq!(from1[0].to_cluster, 0);
    }
}
