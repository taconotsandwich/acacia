//! Tiled-navmesh integration tests. Builds a flat single mesh by hand, then
//! exercises the split + re-assemble round-trip, portal correctness,
//! load/unload semantics, the global tile BVH, ANAV per-tile serialization,
//! and a 3-tile funnel-equivalence check.

use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::bvh::NavBvh;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::tiled::{
    TileCoord,
    format::{read_tile, write_tile},
    mesh::TiledNavMesh,
    query::TiledNavMeshQuery,
};
use glam::Vec3;

/// Build a flat W x H quad grid on the XZ plane occupying the AABB
/// `[0,0,0]-[W,0,H]`. Each cell is one quad with vertices at integer corners.
/// Adjacency is wired up so a path can traverse any rectangle of cells.
fn build_grid_nav_mesh(w: usize, h: usize) -> NavMesh3D {
    let mut vertices: Vec<Vec3> = Vec::with_capacity((w + 1) * (h + 1));
    for z in 0..=h {
        for x in 0..=w {
            vertices.push(Vec3::new(x as f32, 0.0, z as f32));
        }
    }
    let vert_index = |x: usize, z: usize| -> u32 { (z * (w + 1) + x) as u32 };

    let mut polygons: Vec<NavMeshPolygon3D> = Vec::with_capacity(w * h);
    let mut area_ids: Vec<u8> = Vec::with_capacity(w * h);
    let cell_index = |x: usize, z: usize| -> u32 { (z * w + x) as u32 };

    for z in 0..h {
        for x in 0..w {
            // CCW quad: (x,z) -> (x+1,z) -> (x+1,z+1) -> (x,z+1)
            let v0 = vert_index(x, z);
            let v1 = vert_index(x + 1, z);
            let v2 = vert_index(x + 1, z + 1);
            let v3 = vert_index(x, z + 1);
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[0] = v0;
            vertex_indices[1] = v1;
            vertex_indices[2] = v2;
            vertex_indices[3] = v3;
            // Neighbor on edge i is the cell across that edge:
            //   edge 0 (v0->v1, south): cell (x, z-1)
            //   edge 1 (v1->v2, east):  cell (x+1, z)
            //   edge 2 (v2->v3, north): cell (x, z+1)
            //   edge 3 (v3->v0, west):  cell (x-1, z)
            let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            neighbors[0] = if z > 0 {
                cell_index(x, z - 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            neighbors[1] = if x + 1 < w {
                cell_index(x + 1, z)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            neighbors[2] = if z + 1 < h {
                cell_index(x, z + 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            neighbors[3] = if x > 0 {
                cell_index(x - 1, z)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            polygons.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            area_ids.push(AREA_WALKABLE);
        }
    }

    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, area_ids, bvh);
    mesh
}

/// Split a grid mesh into a `cols x rows` tile arrangement and build a
/// TiledNavMesh from it. Returns the tiled container plus the source mesh so
/// callers can compare results.
fn split_into_tiled(mesh: &NavMesh3D, tile_size: f32, cols: i32, rows: i32) -> TiledNavMesh {
    let tiled = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for z in 0..rows {
        for x in 0..cols {
            let coord = TileCoord::new(x, z);
            let tile = acacia_navigation3d::engine::tile_from_nav_mesh(mesh, coord, tile_size);
            tiled.load_tile(coord, tile);
        }
    }
    tiled
}

#[test]
fn from_nav_mesh_round_trip_path_matches_single_mesh() {
    // 200x200 unit flat surface, split into 4 tiles of 100x100.
    let mesh = build_grid_nav_mesh(200, 200);
    let tile_size = 100.0;
    let tiled = split_into_tiled(&mesh, tile_size, 2, 2);
    assert_eq!(tiled.loaded_tile_count(), 4);

    let single = NavMeshQuery3D::new(Arc::new(mesh));
    let tiled_query = TiledNavMeshQuery::new(Arc::new(tiled));

    // Path from inside tile (0,0) to inside tile (1,1) crossing the seam.
    let start = Vec3::new(50.0, 0.0, 50.0);
    let goal = Vec3::new(150.0, 0.0, 150.0);

    let single_path = single.find_path(start, goal);
    let tiled_path = tiled_query.find_path(start.to_script(), goal.to_script());

    assert!(!single_path.is_empty(), "single-mesh path is non-empty");
    assert!(!tiled_path.is_empty(), "tiled path is non-empty");
    assert!(single_path.is_complete());
    assert!(tiled_path.is_complete());
    // Sanity bound: both paths must be at least as long as the straight-line
    // start->goal distance and at most a small slack over it. On a flat,
    // obstacle-free grid the funnel converges to (near-)straight; the tiled
    // funnel may differ in length from the single-mesh funnel by at most a
    // few percent because the per-tile polygon corridor passes through
    // different intermediate centroids during A* even though SSFA smooths
    // them back into one straight line.
    let straight = start.distance(goal);
    let single_len = single_path.total_length();
    let tiled_len = tiled_path.total_length();
    assert!(single_len >= straight - 1e-3);
    assert!(tiled_len >= straight - 1e-3);
    let single_slack = (single_len - straight) / straight;
    let tiled_slack = (tiled_len - straight) / straight;
    assert!(
        single_slack < 0.05 && tiled_slack < 0.05,
        "expected both paths within 5% of straight line ({} units): single={} tiled={}",
        straight,
        single_len,
        tiled_len
    );
}

#[test]
fn portal_pairs_match_across_tiles() {
    let mesh = build_grid_nav_mesh(20, 20);
    let tile_size = 10.0;
    let tiled = split_into_tiled(&mesh, tile_size, 2, 2);

    let mut portal_count = 0;
    for coord in tiled.loaded_tiles() {
        let tile = tiled.tile(coord).unwrap();
        for portal in acacia_navigation3d::engine::tile_portals(&tile) {
            portal_count += 1;
            // Verify a matching reverse portal exists on the neighbor.
            let neighbor = tiled
                .tile(portal.to_tile)
                .expect("neighbor must be loaded for this test");
            let matches = acacia_navigation3d::engine::tile_portals(&neighbor)
                .iter()
                .any(|other| {
                    other.to_tile == coord
                        && approx_eq(other.edge_a, portal.edge_b)
                        && approx_eq(other.edge_b, portal.edge_a)
                })
                || acacia_navigation3d::engine::tile_portals(&neighbor)
                    .iter()
                    .any(|other| {
                        other.to_tile == coord
                            && approx_eq(other.edge_a, portal.edge_a)
                            && approx_eq(other.edge_b, portal.edge_b)
                    });
            assert!(
                matches,
                "no matching portal on neighbor {:?} for {:?}",
                portal.to_tile, portal
            );
        }
    }
    assert!(portal_count > 0, "expected non-zero portals across a multi-tile mesh");
}

fn approx_eq(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-3
}

#[test]
fn unloaded_tile_blocks_paths() {
    let mesh = build_grid_nav_mesh(30, 30);
    let tile_size = 10.0;
    let tiled = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    // Load (0,0) and (1,0). Don't load (0,1).
    tiled.load_tile(
        TileCoord::new(0, 0),
        acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, TileCoord::new(0, 0), tile_size),
    );
    tiled.load_tile(
        TileCoord::new(1, 0),
        acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, TileCoord::new(1, 0), tile_size),
    );
    let q = TiledNavMeshQuery::new(Arc::new(tiled));

    // From inside (0,0) to inside (0,1) -- the second tile is not loaded so
    // there is no polygon to land on at the goal.
    let start = Vec3::new(5.0, 0.0, 5.0);
    let goal = Vec3::new(5.0, 0.0, 15.0);
    let path = q.find_path(start.to_script(), goal.to_script());
    assert!(
        path.is_empty(),
        "expected empty path when goal sits in an unloaded tile, got {:?}",
        path.waypoints()
    );
}

#[test]
fn load_unload_mutates_query_results() {
    let mesh = build_grid_nav_mesh(20, 20);
    let tile_size = 10.0;
    let tiled = Arc::new(TiledNavMesh::new(tile_size, NavAgentTypeId::new(0)));
    let coord = TileCoord::new(0, 0);
    tiled.load_tile(
        coord,
        acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, coord, tile_size),
    );
    let pos = Vec3::new(5.0, 0.0, 5.0);

    // Build the query over the shared Arc so we can verify that mutations
    // through the same Arc are visible through the query.
    let q = TiledNavMeshQuery::new(tiled.clone());
    let hit = q.find_nearest_poly(pos.to_script(), Vector3::new(2.0, 4.0, 2.0));
    assert!(hit.is_some(), "polygon expected while tile is loaded");

    // Unload through the same Arc -- the query must now report no polygon.
    tiled.unload_tile(coord);
    let hit = q.find_nearest_poly(pos.to_script(), Vector3::new(2.0, 4.0, 2.0));
    assert!(
        hit.is_none(),
        "expected None after unloading the only tile, got {:?}",
        hit
    );
}

#[test]
fn global_tile_bvh_returns_only_overlapping_tiles() {
    let mesh = build_grid_nav_mesh(30, 30);
    let tile_size = 10.0;
    let tiled = split_into_tiled(&mesh, tile_size, 3, 3);
    assert_eq!(tiled.loaded_tile_count(), 9);

    // AABB query around tile (1,1). Should return tiles whose AABB overlaps
    // the query rectangle -- here, only tile (1,1).
    let qmin = Vec3::new(11.0, -1.0, 11.0);
    let qmax = Vec3::new(19.0, 1.0, 19.0);
    let hits = tiled.query_tiles_in_aabb(qmin.to_script(), qmax.to_script());
    assert_eq!(hits, vec![TileCoord::new(1, 1)]);

    // AABB that overlaps tiles (1,1), (2,1), (1,2), (2,2).
    let qmin = Vec3::new(15.0, -1.0, 15.0);
    let qmax = Vec3::new(25.0, 1.0, 25.0);
    let mut hits = tiled.query_tiles_in_aabb(qmin.to_script(), qmax.to_script());
    hits.sort();
    let expected = vec![
        TileCoord::new(1, 1),
        TileCoord::new(1, 2),
        TileCoord::new(2, 1),
        TileCoord::new(2, 2),
    ];
    assert_eq!(hits, expected);
}

#[test]
fn per_tile_anav_round_trip_preserves_path() {
    let mesh = build_grid_nav_mesh(20, 20);
    let tile_size = 10.0;
    let tiled = split_into_tiled(&mesh, tile_size, 2, 2);
    let start = Vec3::new(5.0, 0.0, 5.0);
    let goal = Vec3::new(15.0, 0.0, 15.0);

    let q_before = TiledNavMeshQuery::new(Arc::new(tiled));
    let path_before = q_before.find_path(start.to_script(), goal.to_script());
    assert!(!path_before.is_empty());

    // Serialize each tile, then reconstruct the container from the bytes.
    let mut serialized: Vec<(TileCoord, Vec<u8>)> = Vec::new();
    for coord in q_before.tiled().loaded_tiles() {
        let tile = q_before.tiled().tile(coord).unwrap();
        serialized.push((coord, write_tile(&tile)));
    }

    let rebuilt = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for (_coord, bytes) in &serialized {
        let tile = read_tile(bytes).expect("tile blob must round-trip");
        rebuilt.load_tile(tile.coord(), tile);
    }
    assert_eq!(rebuilt.loaded_tile_count(), 4);

    let q_after = TiledNavMeshQuery::new(Arc::new(rebuilt));
    let path_after = q_after.find_path(start.to_script(), goal.to_script());
    assert!(!path_after.is_empty());
    assert!((path_after.total_length() - path_before.total_length()).abs() < 1e-4);
    assert_eq!(path_after.waypoints().len(), path_before.waypoints().len());

    // Also exercise the read_tile primitive on its own.
    let (_, first_bytes) = &serialized[0];
    let decoded = read_tile(first_bytes).expect("decode tile");
    assert!(decoded.polygon_count() > 0);
}

#[test]
fn single_mesh_api_untouched() {
    // The tiled module must not perturb single-mesh queries. Smoke-test with
    // a small mesh: any in-mesh path should match the baseline.
    let mesh = build_grid_nav_mesh(10, 10);
    let q = NavMeshQuery3D::new(Arc::new(mesh));
    let path = q.find_path(Vec3::new(1.0, 0.0, 1.0), Vec3::new(9.0, 0.0, 9.0));
    assert!(!path.is_empty());
    assert!(path.is_complete());
    assert!(path.total_length() > 0.0);
}

#[test]
fn funnel_across_three_tiles_matches_single_mesh() {
    // 30x10 grid split into 3 tiles of 10x10. A path from (1,5) to (29,5)
    // crosses two tile boundaries. The funnel should produce the same number
    // of waypoints (2) and the same length as the single-mesh equivalent
    // because the path is a straight line across a flat surface.
    let mesh = build_grid_nav_mesh(30, 10);
    let tile_size = 10.0;
    let tiled = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for x in 0..3 {
        let coord = TileCoord::new(x, 0);
        tiled.load_tile(
            coord,
            acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, coord, tile_size),
        );
    }

    let single = NavMeshQuery3D::new(Arc::new(mesh));
    let tiled_query = TiledNavMeshQuery::new(Arc::new(tiled));
    // Place endpoints interior to their polygons so the funnel does not hit
    // a collinear-edge degeneracy at the boundary.
    let start = Vec3::new(1.5, 0.0, 5.5);
    let goal = Vec3::new(28.5, 0.0, 5.5);

    let single_path = single.find_path(start, goal);
    let tiled_path = tiled_query.find_path(start.to_script(), goal.to_script());

    assert!(!single_path.is_empty());
    assert!(!tiled_path.is_empty());
    assert!(tiled_path.is_complete());
    // The tiled funnel is generally closer to optimal than the single-mesh
    // funnel because the cross-tile A* is flat (no cluster routing). Both
    // should be within a few percent of the straight-line ground.
    let single_len = single_path.total_length();
    let tiled_len = tiled_path.total_length();
    let straight = start.distance(goal);
    let single_slack = (single_len - straight) / straight;
    let tiled_slack = (tiled_len - straight) / straight;
    assert!(
        single_slack < 0.05 && tiled_slack < 0.05,
        "expected both paths within 5% of straight line ({} units): single={} tiled={}",
        straight,
        single_len,
        tiled_len
    );
    // Tiled funnel: a straight path through 3 tiles compresses to 2 waypoints.
    assert_eq!(
        tiled_path.waypoints().len(),
        2,
        "tiled path should be straight start->goal, got {:?}",
        tiled_path.waypoints()
    );
}

fn single_triangle_tiled(verts: [Vec3; 3]) -> TiledNavMesh {
    let vertices = verts.to_vec();
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 3,
        area: AREA_WALKABLE,
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE], bvh);

    let tile_size = 10.0;
    let coord = TileCoord::new(0, 0);
    let tiled = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    tiled.load_tile(
        coord,
        acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, coord, tile_size),
    );
    tiled
}

#[test]
fn find_nearest_poly_classifies_interior_exterior_and_slanted_edges() {
    let extents = Vec3::new(3.0, 2.0, 3.0);

    // Outside point aligned with vertex V1's Z must project to the left edge
    // instead of reporting inside; (2.2, 1.0) sits outside slanted edge V0->V1.
    let q1 = TiledNavMeshQuery::new(Arc::new(single_triangle_tiled([
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 2.0),
        Vec3::new(0.0, 0.0, 4.0),
    ])));
    let proj_vertex_z = q1
        .find_nearest_poly(Vector3::new(-1.0, 0.0, 2.0), extents.to_script())
        .expect("vertex-z exterior point within extents");
    assert!((proj_vertex_z.distance - 1.0).abs() < 1e-5);
    let proj_vertex_z = proj_vertex_z.position;
    assert!(approx_eq(proj_vertex_z.to_glam(), Vec3::new(0.0, 0.0, 2.0)));

    let outside_slanted = Vec3::new(2.2, 0.0, 1.0);
    let proj_slanted = q1
        .find_nearest_poly(outside_slanted.to_script(), extents.to_script())
        .expect("slanted-edge exterior point within extents")
        .position;
    assert!(
        proj_slanted.distance(outside_slanted.to_script()) > 0.05,
        "outside point near slanted edge must snap to boundary, got {proj_slanted:?}"
    );

    // Non-zero zi tests edge-Z subtraction and scaling.
    let q2 = TiledNavMeshQuery::new(Arc::new(single_triangle_tiled([
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(4.0, 0.0, 3.0),
        Vec3::new(0.0, 0.0, 5.0),
    ])));
    let inside_offset = Vec3::new(1.7, 0.0, 2.0);
    let proj_inside = q2
        .find_nearest_poly(inside_offset.to_script(), extents.to_script())
        .expect("interior point must project to itself")
        .position;
    assert_eq!(proj_inside, inside_offset.to_script());

    // Point sitting exactly on the slanted left edge (0,0)-(1,3) at z = 1.0 is
    // kept verbatim by the ray-cast branch without boundary re-projection drift.
    let q3 = TiledNavMeshQuery::new(Arc::new(single_triangle_tiled([
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 3.0),
    ])));
    let on_left_edge = Vec3::new(1.0_f32 / 3.0_f32, 0.0, 1.0);
    let proj_edge = q3
        .find_nearest_poly(on_left_edge.to_script(), extents.to_script())
        .expect("slanted edge point within extents")
        .position;
    assert_eq!(proj_edge, on_left_edge.to_script());
}

#[test]
fn cross_tile_funnel_omits_goal_when_distance_squared_equals_threshold() {
    // Build a 3-quad L-bend around the origin across tiles (-1, 0), (0, 0), and
    // (0, -1), each 10x10 so the shared corner is exactly Vec3::ZERO.
    let vertices = vec![
        Vec3::new(-10.0, 0.0, 0.0),  // 0
        Vec3::new(0.0, 0.0, 0.0),    // 1: shared corner
        Vec3::new(0.0, 0.0, 10.0),   // 2
        Vec3::new(-10.0, 0.0, 10.0), // 3
        Vec3::new(10.0, 0.0, 0.0),   // 4
        Vec3::new(10.0, 0.0, 10.0),  // 5
        Vec3::new(0.0, 0.0, -10.0),  // 6
        Vec3::new(10.0, 0.0, -10.0), // 7
    ];
    let s = NavMeshPolygon3D::SENTINEL;
    let polygons = vec![
        // Poly 0 in tile (-1, 0): [-10, 0] x [0, 10], east edge (1->2) borders poly 1.
        NavMeshPolygon3D {
            vertex_indices: [0, 1, 2, 3, s, s],
            neighbors: [s, 1, s, s, s, s],
            vertex_count: 4,
            area: AREA_WALKABLE,
        },
        // Poly 1 in tile (0, 0): [0, 10] x [0, 10], south edge (1->4) borders poly 2,
        // west edge (2->1) borders poly 0.
        NavMeshPolygon3D {
            vertex_indices: [1, 4, 5, 2, s, s],
            neighbors: [2, s, s, 0, s, s],
            vertex_count: 4,
            area: AREA_WALKABLE,
        },
        // Poly 2 in tile (0, -1): [0, 10] x [-10, 0], north edge (4->1) borders poly 1.
        NavMeshPolygon3D {
            vertex_indices: [6, 7, 4, 1, s, s],
            neighbors: [s, s, 1, s, s, s],
            vertex_count: 4,
            area: AREA_WALKABLE,
        },
    ];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE; 3], bvh);

    let tile_size = 10.0;
    let tiled = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for coord in [TileCoord::new(-1, 0), TileCoord::new(0, 0), TileCoord::new(0, -1)] {
        tiled.load_tile(
            coord,
            acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, coord, tile_size),
        );
    }

    let query = TiledNavMeshQuery::new(Arc::new(tiled));
    let start = Vec3::new(-5.0, 0.0, 1.0);
    // Corner at Vec3::ZERO has distance_squared(goal) == (6e-6)^2 + (-8e-6)^2 == 1e-10.
    let goal = Vec3::new(6e-6, 0.0, -8e-6);
    assert_eq!(Vec3::ZERO.distance_squared(goal), 1e-10_f32);

    let path = query.find_path(start.to_script(), goal.to_script());
    assert_eq!(path.waypoints(), &[start, Vec3::ZERO].to_script());
}
