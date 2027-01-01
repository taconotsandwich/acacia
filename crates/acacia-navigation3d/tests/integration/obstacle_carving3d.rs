//! Per-floor 3D carving end-to-end tests. Build a hand-authored navmesh
//! consisting of two flat grids at different world-space Y levels (ground
//! floor at Y=0, second floor at Y=5) and verify that
//! [`NavigationWorld3D::recarve_with_volumes`] only removes polygons whose
//! Y range overlaps the obstacle's vertical extent.
//!
//! Geometry:
//! - Ground-floor grid: 4x4 quads on the XZ plane at Y=0, indices 0..16
//! - Second-floor grid: 4x4 quads on the XZ plane at Y=5, indices 16..32
//!
//! No adjacency between the two floors -- they are independent meshes
//! occupying the same XZ region. Carving the first floor must leave the
//! second floor untouched and vice versa.

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, ObstacleVolume};
use glam::{Vec2, Vec3};

const N: usize = 4;

/// Build two non-connected flat grids stacked on the Y axis: ground at
/// `y_ground`, second floor at `y_upper`. Each grid is `N` x `N` quads.
fn two_floor_nav_mesh(y_ground: f32, y_upper: f32) -> NavMesh3D {
    let cols = N + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * cols * 2);

    // Ground floor vertices.
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, y_ground, r as f32));
        }
    }
    let ground_vert_offset = 0_u32;

    // Second floor vertices.
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, y_upper, r as f32));
        }
    }
    let upper_vert_offset = (cols * cols) as u32;

    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(N * N * 2);

    let vert_idx = |offset: u32, c: usize, r: usize| -> u32 { offset + (r * cols + c) as u32 };

    let push_grid = |polys: &mut Vec<NavMeshPolygon3D>, vert_offset: u32, poly_offset: u32| {
        for r in 0..N {
            for c in 0..N {
                let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
                if r > 0 {
                    neighbors[0] = poly_offset + ((r - 1) * N + c) as u32;
                }
                if c + 1 < N {
                    neighbors[1] = poly_offset + (r * N + c + 1) as u32;
                }
                if r + 1 < N {
                    neighbors[2] = poly_offset + ((r + 1) * N + c) as u32;
                }
                if c > 0 {
                    neighbors[3] = poly_offset + (r * N + c - 1) as u32;
                }
                let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
                vertex_indices[0] = vert_idx(vert_offset, c, r);
                vertex_indices[1] = vert_idx(vert_offset, c + 1, r);
                vertex_indices[2] = vert_idx(vert_offset, c + 1, r + 1);
                vertex_indices[3] = vert_idx(vert_offset, c, r + 1);
                polys.push(NavMeshPolygon3D {
                    vertex_indices,
                    neighbors,
                    vertex_count: 4,
                    area: AREA_WALKABLE,
                });
            }
        }
    };

    push_grid(&mut polys, ground_vert_offset, 0);
    push_grid(&mut polys, upper_vert_offset, (N * N) as u32);

    let area_ids = vec![AREA_WALKABLE; N * N * 2];
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

/// Convex CCW XZ footprint for a box centered at `(cx, cz)`.
fn box_xz_footprint(cx: f32, cz: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(cx - half, cz - half),
        Vec2::new(cx + half, cz - half),
        Vec2::new(cx + half, cz + half),
        Vec2::new(cx - half, cz + half),
    ]
}

/// Whether any polygon in `mesh` is part of the floor at world-space
/// `target_y` (within 0.5m). Used to count surviving polygons per floor.
fn polygons_at_floor(mesh: &NavMesh3D, target_y: f32) -> usize {
    let mut count = 0;
    for poly in mesh.polygons() {
        let mut sum_y = 0.0_f32;
        let mut n = 0_usize;
        for &vi in &poly.vertex_indices[..poly.vertex_count.min(6) as usize] {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(v) = mesh.vertices().get(vi as usize) {
                sum_y += v.y;
                n += 1;
            }
        }
        if n > 0 {
            let avg_y = sum_y / n as f32;
            if (avg_y - target_y).abs() < 0.5 {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn obstacle_on_ground_floor_does_not_carve_second_floor() {
    // Ground floor at Y=0, second floor at Y=5. Obstacle is a 2x2x2 box
    // centered at (1.5, 0, 1.5) so its Y range is [-1, 1]. Even with the
    // 1m head-clearance tolerance the upper floor at Y=5 is out of reach.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), two_floor_nav_mesh(0.0, 5.0));

    let base_ground = polygons_at_floor(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh(),
        0.0,
    );
    let base_upper = polygons_at_floor(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh(),
        5.0,
    );
    assert_eq!(base_ground, N * N, "ground floor must start with NxN polys");
    assert_eq!(base_upper, N * N, "upper floor must start with NxN polys");

    let obstacle = ObstacleVolume {
        footprint_xz: box_xz_footprint(1.5, 1.5, 1.0),
        y_min: -1.0,
        y_max: 1.0,
    };
    acacia_navigation3d::engine::recarve(&mut nav, NavAgentTypeId::new(0), &[obstacle]);

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh();
    let carved_ground = polygons_at_floor(carved, 0.0);
    let carved_upper = polygons_at_floor(carved, 5.0);

    // With boundary retriangulation the ground floor's polygon count
    // may grow (slabs around the obstacle) rather than shrink, so we
    // assert behavior rather than count: the obstacle interior must
    // contain no kept polygons.
    assert_ne!(
        carved_ground, base_ground,
        "ground floor must be perturbed (carved {}, base {})",
        carved_ground, base_ground
    );
    let probe = Vec2::new(1.5, 1.5);
    for poly in carved.polygons() {
        let mut sum_y = 0.0_f32;
        let mut nc = 0_usize;
        for &vi in &poly.vertex_indices[..poly.vertex_count.min(6) as usize] {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(v) = carved.vertices().get(vi as usize) {
                sum_y += v.y;
                nc += 1;
            }
        }
        if nc == 0 {
            continue;
        }
        let avg_y = sum_y / nc as f32;
        if (avg_y - 0.0).abs() > 0.5 {
            continue;
        }
        // Build the polygon's XZ projection and test the probe point.
        let mut xz: Vec<Vec2> = Vec::new();
        for &vi in &poly.vertex_indices[..poly.vertex_count.min(6) as usize] {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(v) = carved.vertices().get(vi as usize) {
                xz.push(Vec2::new(v.x, v.z));
            }
        }
        assert!(
            !point_in_polygon_2d(&xz, probe),
            "ground-floor kept polygon contains the obstacle center"
        );
    }
    assert_eq!(
        carved_upper, base_upper,
        "upper floor must be untouched (carved {}, base {})",
        carved_upper, base_upper
    );
}

#[test]
fn tall_column_obstacle_carves_both_floors() {
    // A floor-to-ceiling column centered at (1.5, 2.5, 1.5) with
    // half_extents (1, 3, 1) spans Y=[-0.5, 5.5], reaching both the
    // ground floor at Y=0 and the upper floor at Y=5.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), two_floor_nav_mesh(0.0, 5.0));

    let base_ground = polygons_at_floor(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh(),
        0.0,
    );
    let base_upper = polygons_at_floor(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh(),
        5.0,
    );

    let column = ObstacleVolume {
        footprint_xz: box_xz_footprint(1.5, 1.5, 1.0),
        y_min: -0.5,
        y_max: 5.5,
    };
    acacia_navigation3d::engine::recarve(&mut nav, NavAgentTypeId::new(0), &[column]);

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh();
    let carved_ground = polygons_at_floor(carved, 0.0);
    let carved_upper = polygons_at_floor(carved, 5.0);
    // With boundary retriangulation each floor's polygon count may
    // grow (slabs around the obstacle). Assert the carve perturbed
    // both floors, then verify the obstacle interior contains no kept
    // polygon on either floor.
    assert_ne!(
        carved_ground, base_ground,
        "ground floor should be perturbed by tall column (carved {}, base {})",
        carved_ground, base_ground
    );
    assert_ne!(
        carved_upper, base_upper,
        "upper floor should be perturbed by tall column (carved {}, base {})",
        carved_upper, base_upper
    );
    let probe = Vec2::new(1.5, 1.5);
    for poly in carved.polygons() {
        let mut xz: Vec<Vec2> = Vec::new();
        for &vi in &poly.vertex_indices[..poly.vertex_count.min(6) as usize] {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(v) = carved.vertices().get(vi as usize) {
                xz.push(Vec2::new(v.x, v.z));
            }
        }
        assert!(
            !point_in_polygon_2d(&xz, probe),
            "kept polygon contains obstacle column center"
        );
    }
}

/// Test helper: even-odd point-in-polygon test in the XZ plane.
fn point_in_polygon_2d(verts: &[Vec2], p: Vec2) -> bool {
    let n = verts.len();
    if n < 3 {
        return false;
    }
    let (px, py) = (p.x, p.y);
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (verts[i].x, verts[i].y);
        let (xj, yj) = (verts[j].x, verts[j].y);
        let intersects = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi + 1e-30) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[test]
fn obstacle_above_nav_mesh_does_not_carve() {
    // Single flat navmesh at Y=0; obstacle floating at Y=10 with
    // half-extents (1, 0.5, 1) -> Y range [9.5, 10.5]. Even with the 1m
    // head-clearance tolerance the expanded range [8.5, 11.5] is far
    // above the navmesh's Y=0, so no polygons should be carved.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), two_floor_nav_mesh(0.0, 100.0));

    let base_ground = polygons_at_floor(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh(),
        0.0,
    );

    let floating = ObstacleVolume {
        footprint_xz: box_xz_footprint(1.5, 1.5, 1.0),
        y_min: 9.5,
        y_max: 10.5,
    };
    acacia_navigation3d::engine::recarve(&mut nav, NavAgentTypeId::new(0), &[floating]);

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh();
    let carved_ground = polygons_at_floor(carved, 0.0);
    assert_eq!(
        carved_ground, base_ground,
        "floating obstacle far above the navmesh must not carve ground floor (carved {}, base {})",
        carved_ground, base_ground
    );
}
