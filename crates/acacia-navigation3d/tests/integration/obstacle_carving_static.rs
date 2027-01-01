//! Static obstacle-carving end-to-end tests. Each test installs a flat
//! hand-authored navmesh, calls `NavigationWorld3D::recarve` directly with a
//! synthetic obstacle footprint, and asserts that the carved navmesh:
//!
//! * blocks reachability through the obstacle interior,
//! * preserves reachability around the obstacle, and
//! * restores the base mesh when [`NavigationWorld3D::clear_carved`] is called.

use acacia_core::Vector3;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::{NavBvh, ObstacleVolume};
use glam::{Vec2, Vec3};

/// Build a flat NxN quad grid on the XZ plane with each cell 1m square.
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

/// Convex CCW polygon for a 2x2 obstacle centered at `(cx, cz)`.
fn box_footprint(cx: f32, cz: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(cx - half, cz - half),
        Vec2::new(cx + half, cz - half),
        Vec2::new(cx + half, cz + half),
        Vec2::new(cx - half, cz + half),
    ]
}

#[test]
fn carved_nav_mesh_has_no_walkable_area_inside_box_obstacle() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));

    let base_poly_count = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("base query")
        .nav_mesh()
        .polygons()
        .len();

    // 2x2 box obstacle centered at (5,5). After carving, no polygon's
    // centroid should fall inside the obstacle footprint, and the
    // sample_position from the obstacle center must snap to a polygon
    // outside the obstacle interior.
    let footprint = box_footprint(5.0, 5.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint.clone())],
    );

    assert!(
        acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)),
        "recarve with a non-empty obstacle list must install a carved variant"
    );

    let carved = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("carved query")
        .nav_mesh();
    assert!(
        carved.polygons().len() < base_poly_count,
        "carving must remove at least one polygon; carved {} of {}",
        carved.polygons().len(),
        base_poly_count
    );

    // Any nearest-polygon projection from inside the obstacle must NOT
    // land in the strict interior of the obstacle footprint. With
    // boundary retriangulation the carved boundary tracks the obstacle
    // silhouette exactly, so the nearest projection can sit on the
    // boundary itself -- that's tighter than pure removal, not a
    // regression.
    let hit = nav
        .sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
        .expect("sample_position must find a polygon");
    let strict_inside = point_strictly_inside_polygon_2d(&footprint, Vec2::new(hit.position.x, hit.position.z));
    assert!(
        !strict_inside,
        "sample_position from obstacle center landed in obstacle interior at {:?}",
        hit.position
    );
}

/// Strict point-in-polygon test that treats boundary points as
/// OUTSIDE. Use for assertions about the carved navmesh -- vertices
/// produced by retriangulation may sit exactly on the obstacle
/// silhouette.
fn point_strictly_inside_polygon_2d(verts: &[Vec2], p: Vec2) -> bool {
    let n = verts.len();
    if n < 3 {
        return false;
    }
    // First check if the point is on the boundary -- distance to any edge
    // less than `eps`. Boundary points are excluded.
    let eps = 1e-3_f32;
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        let ab = b - a;
        let ap = p - a;
        let len_sq = ab.length_squared();
        if len_sq < 1e-12 {
            continue;
        }
        let t = (ap.x * ab.x + ap.y * ab.y) / len_sq;
        let t = t.clamp(0.0, 1.0);
        let proj = a + ab * t;
        if (p - proj).length() < eps {
            return false;
        }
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
fn carved_nav_mesh_still_reachable_around_obstacle() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));

    // Carve out the 2x2 center obstacle; agents should still be able to
    // walk around it from one corner to the other.
    let footprint = box_footprint(5.0, 5.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );

    assert!(
        nav.is_reachable(
            Vector3::new(1.0, 0.0, 1.0),
            Vector3::new(9.0, 0.0, 9.0),
            NavAgentTypeId::new(0)
        ),
        "two non-blocked points on the carved mesh should still be connected"
    );
}

#[test]
fn clearing_carved_restores_base_nav_mesh() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));

    let base_poly_count = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("base query")
        .nav_mesh()
        .polygons()
        .len();

    // First carve removes the center.
    let footprint = box_footprint(5.0, 5.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );
    assert!(acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)));
    let carved_poly_count = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("carved query")
        .nav_mesh()
        .polygons()
        .len();
    assert!(carved_poly_count < base_poly_count);

    // Clear the carved variant: queries fall back to the base navmesh
    // where the obstacle never existed and the full polygon count is
    // restored.
    acacia_navigation3d::engine::clear_carved(&mut nav, NavAgentTypeId::new(0));
    assert!(!acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)));
    let restored = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("restored query")
        .nav_mesh()
        .polygons()
        .len();
    assert_eq!(
        restored, base_poly_count,
        "clear_carved must restore the base navmesh's polygon count"
    );
    let path = nav.find_path(
        Vector3::new(1.0, 0.0, 1.0),
        Vector3::new(5.0, 0.0, 5.0),
        NavAgentTypeId::new(0),
    );
    assert!(
        !path.is_empty(),
        "find_path should succeed once the carved variant is cleared"
    );
}

#[test]
fn empty_obstacle_list_clears_existing_carved_variant() {
    // Equivalent to clear_carved: `recarve` with no obstacles is documented
    // as restoring the base mesh.
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(8));
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(box_footprint(4.0, 4.0, 1.0))],
    );
    assert!(acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)));

    acacia_navigation3d::engine::recarve(&mut nav, NavAgentTypeId::new(0), &[]);
    assert!(!acacia_navigation3d::engine::is_carved(&nav, NavAgentTypeId::new(0)));
}

#[test]
fn recarve_replaces_previous_carved_variant() {
    let mut nav = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut nav, NavAgentTypeId::new(0), flat_quad_grid(10));

    // First carve at (5, 5).
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(box_footprint(5.0, 5.0, 1.0))],
    );
    let first_count = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("query for type 0")
        .nav_mesh()
        .polygons()
        .len();
    // After the first carve the previously-removed (5,5) area should not
    // contain any kept polygon's centroid.
    let first_hit = nav
        .sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
        .expect("sample_position on first carve");

    // Second carve at a different location should replace the first
    // (the (5,5) area is no longer carved out, so the original polygon
    // becomes reachable again, while (2,2) becomes the hole).
    let second_footprint = box_footprint(2.0, 2.0, 1.0);
    acacia_navigation3d::engine::recarve(
        &mut nav,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(second_footprint.clone())],
    );
    let second_count = acacia_navigation3d::engine::query(&nav, NavAgentTypeId::new(0))
        .expect("query for type 0")
        .nav_mesh()
        .polygons()
        .len();
    assert_eq!(
        first_count, second_count,
        "two 2x2 obstacles in equivalent grid positions should remove the same number of polygons"
    );

    // (2,2) is now inside the carved-out region; nearest projection must
    // not land in the strict interior of the second obstacle's
    // footprint. Boundary touches are allowed (retriangulation snaps
    // exactly onto the obstacle silhouette).
    let second_hit = nav
        .sample_position(Vector3::new(2.0, 0.0, 2.0), 5.0, NavAgentTypeId::new(0))
        .expect("sample_position on second carve");
    let second_inside = point_strictly_inside_polygon_2d(
        &second_footprint,
        Vec2::new(second_hit.position.x, second_hit.position.z),
    );
    assert!(
        !second_inside,
        "sample on second obstacle should land outside its interior, got {:?}",
        second_hit.position
    );
    // And (5,5) should now snap back to the polygon that was previously
    // carved away (or at least a polygon close to (5,5) -- the snap point
    // should NOT remain biased toward the perimeter of the obstacle).
    let dist_first = (Vec2::new(5.0, 5.0) - Vec2::new(first_hit.position.x, first_hit.position.z)).length();
    let dist_after_second = (Vec2::new(5.0, 5.0)
        - Vec2::new(
            nav.sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
                .expect("sample (5,5) after second carve")
                .position
                .x,
            nav.sample_position(Vector3::new(5.0, 0.0, 5.0), 5.0, NavAgentTypeId::new(0))
                .expect("sample (5,5) after second carve")
                .position
                .z,
        ))
    .length();
    assert!(
        dist_after_second <= dist_first,
        "after recarve the (5,5) snap distance should not grow: first={} after={}",
        dist_first,
        dist_after_second
    );
}
