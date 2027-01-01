//! Boundary-retriangulation tests. The carver clips kept
//! polygons against the obstacle footprint via Sutherland-Hodgman-style first-exit
//! slabs in [`acacia_navigation3d::bake::clip`] and feeds the slabs
//! through [`acacia_navigation3d::bake::mesh::retriangulate_polygons`]
//! to produce convex polygons whose boundary tracks the obstacle.
//!
//! These tests exercise four corner cases of the algorithm:
//!
//! * **tighter boundary**: a single base polygon larger than the
//!   obstacle is no longer entirely dropped; instead it becomes a ring
//!   of slabs around the obstacle silhouette.
//! * **no-op carve**: an obstacle entirely outside the navmesh leaves
//!   every polygon untouched.
//! * **full consumption**: an obstacle larger than the polygon drops
//!   the polygon (no slabs survive).
//! * **path tightness**: paths around a small obstacle in a coarse
//!   grid are within 10 % of the straight-line-around-obstacle ideal,
//!   demonstrating that the clipped boundary is meaningfully tighter
//!   than the original grid cell edges.

use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, ObstacleVolume};
use glam::{Vec2, Vec3};

/// Build a flat `n` x `n` quad grid on the XZ plane with each cell 1m
/// square. Identical to the helper used in the other obstacle-carving
/// tests; duplicated here so this file can be read independently.
fn flat_quad_grid(n: usize) -> NavMesh3D {
    let cols = n + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * cols);
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(n * n);
    let poly_idx = |c: usize, r: usize| -> u32 { (r * n + c) as u32 };
    for r in 0..n {
        for c in 0..n {
            let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            if r > 0 {
                neighbors[0] = poly_idx(c, r - 1);
            }
            if c + 1 < n {
                neighbors[1] = poly_idx(c + 1, r);
            }
            if r + 1 < n {
                neighbors[2] = poly_idx(c, r + 1);
            }
            if c > 0 {
                neighbors[3] = poly_idx(c - 1, r);
            }
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[0] = idx(c, r);
            vertex_indices[1] = idx(c + 1, r);
            vertex_indices[2] = idx(c + 1, r + 1);
            vertex_indices[3] = idx(c, r + 1);
            polys.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
        }
    }
    let area_ids = vec![AREA_WALKABLE; n * n];
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

/// Build a single big quad covering `[0..size, 0, 0..size]`. Used to
/// exercise the case where the base mesh has one polygon.
fn single_big_quad(size: f32) -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(size, 0.0, 0.0),
        Vec3::new(size, 0.0, size),
        Vec3::new(0.0, 0.0, size),
    ];
    let mut vi = [NavMeshPolygon3D::SENTINEL; 6];
    vi[0] = 0;
    vi[1] = 1;
    vi[2] = 2;
    vi[3] = 3;
    let poly = NavMeshPolygon3D {
        vertex_indices: vi,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    };
    let polys = vec![poly];
    let area_ids = vec![AREA_WALKABLE];
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

/// CCW XZ footprint for a box centered at `(cx, cz)` with half-extent
/// `half`.
fn box_footprint(cx: f32, cz: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(cx - half, cz - half),
        Vec2::new(cx + half, cz - half),
        Vec2::new(cx + half, cz + half),
        Vec2::new(cx - half, cz + half),
    ]
}

#[test]
fn retriangulation_produces_polygons_tighter_to_obstacle_boundary() {
    // A single 10x10 quad with a centered 2x2 obstacle must be partitioned
    // into a ring of navigable slabs.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), single_big_quad(10.0));

    let footprint = box_footprint(5.0, 5.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint.clone())],
    );

    let mesh = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("carved query")
        .nav_mesh();
    assert!(
        mesh.polygons().len() >= 4,
        "retriangulation should produce at least 4 slabs around the obstacle, got {}",
        mesh.polygons().len()
    );

    // No vertex of any kept polygon may lie strictly inside the
    // obstacle footprint (4..6, 4..6). Vertices on the boundary are
    // allowed -- they ARE the tighter silhouette this test asserts.
    let half_extent = 1.0_f32;
    for poly in mesh.polygons() {
        for &vi in &poly.vertex_indices[..poly.vertex_count.min(6) as usize] {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let v = mesh.vertices()[vi as usize];
            let dx = (v.x - 5.0).abs();
            let dz = (v.z - 5.0).abs();
            // Strictly inside obstacle interior: |dx| < half AND |dz|
            // < half (with a tiny epsilon so boundary points qualify
            // as "on the boundary", not "inside").
            let strictly_inside = dx < half_extent - 1e-3 && dz < half_extent - 1e-3;
            assert!(
                !strictly_inside,
                "vertex {:?} is strictly inside the obstacle footprint",
                v
            );
        }
    }
}

#[test]
fn retriangulation_with_no_overlap_preserves_original_polygons() {
    // Base: 5x5 quad grid. Obstacle entirely outside the navmesh AABB
    // (centered at (100, 100)) so no polygon overlaps. Carved mesh
    // must have the same polygons in the same order, indistinguishable
    // from the base except for the carved variant flag.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    let base_clone = flat_quad_grid(5);
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(5));

    let footprint = box_footprint(100.0, 100.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("carved query")
        .nav_mesh();
    assert_eq!(
        carved.polygons().len(),
        base_clone.polygons().len(),
        "no-overlap carve must preserve polygon count"
    );
    for (a, b) in carved.polygons().iter().zip(base_clone.polygons().iter()) {
        assert_eq!(a.vertex_indices, b.vertex_indices);
        assert_eq!(a.vertex_count, b.vertex_count);
        assert_eq!(a.area, b.area);
        // Neighbors are rebuilt -- compare the sentinel pattern by
        // counting non-border edges (the count must be the same as the
        // base mesh because no polygons were dropped or split).
        let count_a = a.neighbors.iter().filter(|&&n| n != NavMeshPolygon3D::SENTINEL).count();
        let count_b = b.neighbors.iter().filter(|&&n| n != NavMeshPolygon3D::SENTINEL).count();
        assert_eq!(count_a, count_b, "no-overlap carve must preserve adjacency");
    }
}

#[test]
fn retriangulation_with_obstacle_consuming_entire_polygon_removes_it() {
    // Base: single 4x4 quad covering (0..4, 0..4). Obstacle: 10x10 box
    // centered at (2, 2). Polygon is entirely inside the obstacle, so
    // every slab is empty -> polygon is dropped.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), single_big_quad(4.0));

    let footprint = box_footprint(2.0, 2.0, 5.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("carved query")
        .nav_mesh();
    assert!(
        carved.polygons().is_empty(),
        "obstacle larger than the only polygon must produce an empty navmesh, got {} polygons",
        carved.polygons().len()
    );
}

#[test]
fn path_around_retriangulated_obstacle_tracks_boundary() {
    // A centered 1x1 obstacle in a 10x10 grid should leave a walkable strip
    // immediately outside its south edge.
    //
    // We start and end SLIGHTLY off the obstacle line (z = 4.5 is
    // the obstacle's south edge, so going from (1, 4.45) to (9,
    // 4.45) stays just below it and never has to detour). Asserts
    // the path stays within 1% of the straight-line distance.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));

    let footprint = box_footprint(5.0, 5.0, 0.5);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );

    let start = Vec3::new(1.0, 0.0, 4.45);
    let goal = Vec3::new(9.0, 0.0, 4.45);
    let path = nav.find_path(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    assert!(!path.is_empty(), "carved mesh must yield a path");
    assert!(path.is_complete(), "carved mesh must yield a complete path");

    // Retriangulation keeps the strip at z = 4..4.5 walkable, allowing an
    // essentially straight eight-meter path along z = 4.45.
    let straight = 8.0_f32;
    let actual = path.total_length();
    let ratio = actual / straight;
    assert!(
        ratio < 1.01,
        "retriangulated path length {} should be within 1% of {} (ratio {})",
        actual,
        straight,
        ratio
    );
}
