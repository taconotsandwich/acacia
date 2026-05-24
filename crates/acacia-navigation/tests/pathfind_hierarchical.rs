//! Integration tests for hierarchical A* (HPA*).
//!
//! The hierarchical layer must:
//!
//! 1. Take the same-cluster fast path when start and goal share a cluster,
//!    bypassing the abstract A* entirely.
//! 2. Produce paths whose length is equivalent to flat A* (within float
//!    epsilon) on the fixtures shared with the flat tests.
//! 3. Cross multiple clusters correctly when start and goal are far apart.
//! 4. Smooth the corridor with the funnel and produce identical waypoints to
//!    the flat-A* + funnel pipeline.
//! 5. Return an empty path when the goal cluster is unreachable from the
//!    start cluster.
//! 6. Round-trip through ANAV serialization with the cluster section
//!    intact.

use acacia_navigation::bake::NavMeshBakeSettings;
use acacia_navigation::navmesh::{ClusterPortal, NavMesh, NavMeshPolygon};
use acacia_navigation::query::NavMeshQuery;
use acacia_navigation::serialize::{read_navmesh, write_navmesh};
use acacia_navigation::{hpa_counters, AgentType, BakeSurface, NavMeshBuilder};
use glam::Vec3;
use std::sync::{Arc, Mutex, OnceLock};

/// Serialize tests that touch the global HPA counters so they don't race when
/// `cargo test` runs them in parallel. Tolerates poisoning so a panicking
/// counter-aware test doesn't take down its sibling tests.
fn counter_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Bake a flat 10x10 m quad. The bake produces enough polygons that the
/// clustering BFS partitions them into multiple clusters when the threshold
/// is small, but the natural 0.3-m cell size keeps the count below
/// `TARGET_CLUSTER_SIZE` so we get one cluster here. Several tests rely on
/// the deterministic shape of this fixture.
fn bake_flat_quad(size: f32) -> NavMesh {
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(size, 0.0, 0.0);
    let v2 = Vec3::new(size, 0.0, size);
    let v3 = Vec3::new(0.0, 0.0, size);
    let surface = BakeSurface {
        vertices: vec![v0, v1, v2, v3],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    };
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(surface);
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    builder.bake(&agent, &settings).expect("flat quad bake")
}

/// A large flat 30x30 m surface, voxelized aggressively so the polygon mesh
/// contains many small polygons. With enough polygons (>= TARGET_CLUSTER_SIZE),
/// the BFS clustering pass partitions the surface across multiple clusters
/// and the abstract pathfinder must route across cluster boundaries.
fn bake_dumbbell() -> NavMesh {
    let size = 80.0_f32;
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(size, 0.0, 0.0);
    let v2 = Vec3::new(size, 0.0, size);
    let v3 = Vec3::new(0.0, 0.0, size);
    let surface = BakeSurface {
        vertices: vec![v0, v1, v2, v3],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    };
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(surface);
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings {
        // Aggressive voxelization + tight edge limit produces several
        // hundred small polygons over an 80x80 surface so the BFS clustering
        // pass spreads them across multiple clusters.
        cell_size: 0.5,
        cell_height: 0.2,
        max_edge_length: 1.0,
        max_simplification_error: 0.5,
        max_verts_per_poly: 3,
        min_region_area: 1,
        merge_region_area: 1,
        ..Default::default()
    };
    builder.bake(&agent, &settings).expect("large surface bake")
}

/// Manually-clustered fixture: a 3-polygon strip with each polygon in its own
/// cluster so the hierarchical A* must cross all three to reach the goal.
fn three_cluster_chain() -> NavMesh {
    let mut mesh = NavMesh::new(0);
    // Three triangles in a strip:
    //   t0: (v0,v1,v2)   cluster 0
    //   t1: (v1,v3,v2)   cluster 1
    //   t2: (v3,v5,v2)   cluster 2
    mesh = manually_clustered_chain(mesh);
    mesh
}

fn manually_clustered_chain(mut mesh: NavMesh) -> NavMesh {
    // Three triangles in a strip on the y=0 plane, CCW from above:
    //
    //   v2(0,0,1) -- v3(1,0,1) -- v5(2,0,1)
    //   |         t1  /  \  t2       |
    //   v0(0,0,0) -- v1(1,0,0) -- v4(2,0,0)
    //
    // t0 uses (0,1,2) so its edge (1,2) connects to t1.
    // t1 uses (1,3,2) so its edge (1,3) connects to t2 and (2,1) to t0.
    // t2 uses (1,4,5) (wait -- not adjacent to t1). Adjacency requires a
    // shared edge with matching vertex indices. We want t2 to share edge
    // (1,3) with t1 -- but (1,3) is in t1 as (1->3). For t2 to share this
    // edge it needs vertex 1 and vertex 3 consecutive (in opposite winding).
    // t2 = (3,1,5)? Edges: (3,1), (1,5), (5,3). Wait t2 wants 5 in the
    // upper-right at (2,0,1). What's the third vertex?
    //
    // Triangle t2 = (1, 4, 3): vertices (1,0,0), (2,0,0), (1,0,1). Edges
    // (1,4), (4,3), (3,1). The edge (3,1) is the reverse of t1's (1,3) edge
    // -> they share an edge and become adjacent. The geometry is a right
    // triangle at the lower-right of the strip.
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(2.0, 0.0, 0.0),
    ];
    let polys = vec![
        // t0: (0,1,2). Edge (1,2) (slot 1) shared with t1.
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
        ),
        // t1: (1,3,2). Edge (1,3) (slot 0) shared with t2; edge (2,1) (slot 2)
        // shared with t0.
        make_triangle([1, 3, 2], [2, NavMeshPolygon::SENTINEL, 0]),
        // t2: (1,4,3). Edge (3,1) (slot 2) shared with t1.
        make_triangle(
            [1, 4, 3],
            [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 1],
        ),
    ];
    let area_ids = vec![
        acacia_navigation::AREA_WALKABLE,
        acacia_navigation::AREA_WALKABLE,
        acacia_navigation::AREA_WALKABLE,
    ];
    let bvh = acacia_navigation::NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    // Force each polygon into its own cluster so the test exercises the
    // multi-cluster abstract search.
    force_clusters(&mut mesh, &[0, 1, 2]);
    mesh
}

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
        area: acacia_navigation::AREA_WALKABLE,
    }
}

/// Override the cluster ids on `mesh` to a hand-authored layout and rebuild
/// the portal graph. Used by tests that need a specific topology rather than
/// the BFS-default partition.
fn force_clusters(mesh: &mut NavMesh, ids: &[u16]) {
    assert_eq!(ids.len(), mesh.polygons().len());
    // Use the internal serialize round-trip to round-trip the cluster index
    // via a fresh write/read pair, which is the safest way to update the
    // private fields from outside the crate. We hand-write an ANAV blob
    // that mirrors `mesh` but with `ids` substituted in the cluster section.
    let mut blob = write_navmesh(mesh);
    // Find the cluster section: it starts after the BVH section. We can
    // recover its byte offset by replaying the writer for the upstream
    // sections.
    let cluster_section_start = compute_cluster_section_start(mesh);
    // The cluster_count is the first u32 of the cluster section.
    let cluster_count = (ids.iter().copied().max().unwrap_or(0) as u32) + 1;
    blob[cluster_section_start..cluster_section_start + 4]
        .copy_from_slice(&cluster_count.to_le_bytes());
    // Next u32 is the cluster_ids length, followed by cluster_ids_len * u16.
    let cluster_ids_len = ids.len() as u32;
    blob[cluster_section_start + 4..cluster_section_start + 8]
        .copy_from_slice(&cluster_ids_len.to_le_bytes());
    let base = cluster_section_start + 8;
    let ids_bytes: Vec<u8> = ids.iter().flat_map(|c| c.to_le_bytes()).collect();
    // The original cluster_ids bytes occupied 2*ids.len() bytes; replace
    // them.
    blob.splice(base..base + 2 * ids.len(), ids_bytes);
    // The remainder (cluster_portal_offsets and portals) is now stale; we
    // simply truncate and re-emit with an empty offsets+portals trailer
    // (we rebuild the real portals via the rebuild helper after read).
    let trailer_start = base + 2 * ids.len();
    blob.truncate(trailer_start);
    // Append placeholders for cluster_portal_offsets and portals; the
    // crate's serialize loader needs them to be present (even if zero).
    let offsets_len = cluster_count + 1;
    blob.extend_from_slice(&offsets_len.to_le_bytes());
    for _ in 0..offsets_len {
        blob.extend_from_slice(&0u32.to_le_bytes());
    }
    blob.extend_from_slice(&0u32.to_le_bytes()); // 0 portals

    let mut reloaded = read_navmesh(&blob).expect("rewritten blob should decode");

    // Rebuild the portal graph against the forced cluster_ids by using the
    // public API: write_navmesh always rebuilds via set_for_test/from_baked.
    // Here we round-trip via set_for_test which calls rebuild_clusters_and_portals,
    // but that would re-run BFS clustering. Instead, rebuild_portal_graph is
    // private so we apply a different approach: bake a fresh test mesh by
    // reading the rewritten blob (which has the forced ids), then realize the
    // portals via a re-pack through write/read with a hand-built portal
    // payload. Simpler: round-trip again, but this time keep the cluster_ids
    // *and* write portals manually.
    //
    // The portal graph for `reloaded` is currently empty because we wrote a
    // zero-portal trailer. Compute the portals here in test code and
    // hand-write them into the blob.
    let portals = compute_portals(&reloaded);
    let offsets = compute_offsets(&reloaded, &portals);
    let with_portals = rewrite_portal_trailer(&blob, cluster_count, &reloaded, &portals, &offsets);
    reloaded = read_navmesh(&with_portals).expect("rewritten blob with portals should decode");
    *mesh = reloaded;
}

fn compute_cluster_section_start(mesh: &NavMesh) -> usize {
    // Header (4 magic + 4 version + 5*4 fixed + 24 bounds) = 52 bytes.
    let mut offset = 52usize;
    // vertices: 12 bytes each.
    offset += mesh.vertices().len() * 12;
    // polygons: 52 bytes each.
    offset += mesh.polygons().len() * 52;
    // detail vertices: 12 bytes each.
    offset += mesh.detail_vertices().len() * 12;
    // detail_tri_count + detail_triangles
    offset += 4;
    offset += mesh.detail_triangles().len() * 4;
    // off_mesh_links: variable size (start12 + end12 + 2 flags + width4 + tag_len4 + tag_len bytes)
    for link in mesh.off_mesh_links() {
        offset += 34 + link.tag.len();
    }
    // area_ids
    offset += 4 + mesh.area_ids().len();
    // bvh
    offset += 4 + mesh.bvh().nodes.len() * 28;
    offset
}

fn compute_portals(mesh: &NavMesh) -> Vec<ClusterPortal> {
    let mut out = Vec::new();
    let polygons = mesh.polygons();
    for (idx, poly) in polygons.iter().enumerate() {
        let from_cluster = mesh.polygon_cluster(idx as u32);
        if from_cluster == ClusterPortal::CLUSTER_NONE {
            continue;
        }
        let n = poly.vertex_count as usize;
        for e in 0..n {
            let neighbor = poly.neighbors[e];
            if neighbor == NavMeshPolygon::SENTINEL {
                continue;
            }
            let ni = neighbor as usize;
            let to_cluster = mesh.polygon_cluster(neighbor);
            if to_cluster == ClusterPortal::CLUSTER_NONE || to_cluster == from_cluster {
                continue;
            }
            let v0 = poly.vertex_indices[e];
            let v1 = poly.vertex_indices[(e + 1) % n];
            let p0 = mesh.vertices()[v0 as usize];
            let p1 = mesh.vertices()[v1 as usize];
            out.push(ClusterPortal {
                from_cluster,
                to_cluster,
                from_polygon: idx as u32,
                to_polygon: neighbor,
                midpoint: (p0 + p1) * 0.5,
            });
            let _ = ni;
        }
    }
    // Sort by from_cluster so we can build a CSR offsets vec.
    out.sort_by_key(|p| p.from_cluster);
    out
}

fn compute_offsets(mesh: &NavMesh, portals: &[ClusterPortal]) -> Vec<u32> {
    let cluster_count = mesh.cluster_count() as usize;
    let mut out: Vec<u32> = Vec::with_capacity(cluster_count + 1);
    out.push(0);
    let mut cur = 0usize;
    for c in 0..cluster_count {
        while cur < portals.len() && (portals[cur].from_cluster as usize) <= c {
            cur += 1;
        }
        out.push(cur as u32);
    }
    out
}

fn rewrite_portal_trailer(
    blob: &[u8],
    cluster_count: u32,
    mesh: &NavMesh,
    portals: &[ClusterPortal],
    offsets: &[u32],
) -> Vec<u8> {
    // Compute the byte offset of cluster_portal_offsets_len in `blob` so we
    // know where to truncate and re-emit the offsets/portals trailer.
    let cluster_section_start = compute_cluster_section_start(mesh);
    // cluster_count (4) + cluster_ids_len (4) + cluster_ids (2 * N)
    let offsets_start = cluster_section_start + 4 + 4 + 2 * mesh.cluster_ids().len();
    let mut out: Vec<u8> = blob[..offsets_start].to_vec();
    out.extend_from_slice(&(offsets.len() as u32).to_le_bytes());
    for &o in offsets {
        out.extend_from_slice(&o.to_le_bytes());
    }
    out.extend_from_slice(&(portals.len() as u32).to_le_bytes());
    for portal in portals {
        out.extend_from_slice(&portal.from_cluster.to_le_bytes());
        out.extend_from_slice(&portal.to_cluster.to_le_bytes());
        out.extend_from_slice(&portal.from_polygon.to_le_bytes());
        out.extend_from_slice(&portal.to_polygon.to_le_bytes());
        out.extend_from_slice(&portal.midpoint.x.to_le_bytes());
        out.extend_from_slice(&portal.midpoint.y.to_le_bytes());
        out.extend_from_slice(&portal.midpoint.z.to_le_bytes());
    }
    let _ = cluster_count;
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// Fast-path instrumentation: when start and goal sit in the same cluster the
/// hierarchical pathfinder must increment the `same_cluster_hits` counter and
/// not increment `cross_cluster_hits`. We use a global counter so tests must
/// look at *deltas* (the test runner runs tests in parallel and other tests
/// may interleave) -- but a single `find_path` call still produces exactly
/// one increment, on exactly one of the two counters. We force the same-
/// cluster case by feeding a forced-cluster mesh where both endpoints share
/// the same cluster id.
#[path = "pathfind_hierarchical/clusters.rs"]
mod clusters;

#[path = "pathfind_hierarchical/comparisons.rs"]
mod comparisons;
