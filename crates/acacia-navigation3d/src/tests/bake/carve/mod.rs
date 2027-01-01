use super::*;
use acacia_navigation::agent_type::NavAgentTypeId;

fn unit_square_at(cx: f32, cy: f32, half: f32) -> Vec<Vec2> {
    vec![
        Vec2::new(cx - half, cy - half),
        Vec2::new(cx + half, cy - half),
        Vec2::new(cx + half, cy + half),
        Vec2::new(cx - half, cy + half),
    ]
}

/// Wrap an XZ polygon as an [`ObstacleVolume`] with an unbounded Y
/// extent. Used by the carve tests so the existing flat-grid scenarios
/// continue to overlap on Y trivially.
fn full_height_obstacle(footprint: Vec<Vec2>) -> ObstacleVolume {
    ObstacleVolume {
        footprint_xz: footprint,
        y_min: f32::NEG_INFINITY,
        y_max: f32::INFINITY,
    }
}

#[test]
fn polygon_overlap_detects_axis_aligned_overlap() {
    let a = unit_square_at(0.0, 0.0, 1.0);
    let b = unit_square_at(1.0, 1.0, 1.0);
    assert!(polygon_overlaps_2d(&a, &b));
}

#[test]
fn polygon_overlap_rejects_separated_polygons() {
    let a = unit_square_at(0.0, 0.0, 1.0);
    let b = unit_square_at(5.0, 5.0, 1.0);
    assert!(!polygon_overlaps_2d(&a, &b));
}

#[test]
fn polygon_overlap_detects_rotated_overlap() {
    let a = unit_square_at(0.0, 0.0, 1.0);
    // Diamond rotated 45 degrees, centered at (1.0, 0.0).
    let b = vec![
        Vec2::new(1.0, 1.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(0.0, 0.0),
    ];
    assert!(polygon_overlaps_2d(&a, &b));
}

#[test]
fn polygon_overlap_rejects_close_but_separated_diamonds() {
    let a = unit_square_at(0.0, 0.0, 1.0);
    let b = vec![
        Vec2::new(3.0, 1.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(3.0, -1.0),
        Vec2::new(2.0, 0.0),
    ];
    assert!(!polygon_overlaps_2d(&a, &b));
}

#[test]
fn polygon_aabb_matches_bounds() {
    let p = vec![Vec2::new(-2.0, 3.0), Vec2::new(5.0, -1.0), Vec2::new(0.0, 7.0)];
    let (mn, mx) = polygon_aabb_2d(&p);
    assert_eq!(mn, Vec2::new(-2.0, -1.0));
    assert_eq!(mx, Vec2::new(5.0, 7.0));
}

/// Build a flat NxN grid of quads on the XZ plane, each cell 1m square.
/// Used by carving tests for predictable removal patterns.
fn flat_quad_grid(n: usize) -> NavMesh3D {
    // Vertices: (n+1) x (n+1) grid.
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
            // Edge 0: (idx(c, r) -> idx(c+1, r)) bottom -> south neighbor.
            if r > 0 {
                neighbors[0] = poly_idx(c, r - 1);
            }
            // Edge 1: (idx(c+1, r) -> idx(c+1, r+1)) right -> east neighbor.
            if c + 1 < n {
                neighbors[1] = poly_idx(c + 1, r);
            }
            // Edge 2: (idx(c+1, r+1) -> idx(c, r+1)) top -> north neighbor.
            if r + 1 < n {
                neighbors[2] = poly_idx(c, r + 1);
            }
            // Edge 3: (idx(c, r+1) -> idx(c, r)) left -> west neighbor.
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
                area: acacia_navigation::area::AREA_WALKABLE,
            });
        }
    }
    let area_ids = vec![acacia_navigation::area::AREA_WALKABLE; n * n];
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

#[test]
fn carve_with_no_obstacles_returns_equivalent_mesh() {
    let base = flat_quad_grid(5);
    let carved = carve_nav_mesh(&base, &[], 6);
    assert_eq!(carved.polygons().len(), base.polygons().len());
    for (a, b) in carved.polygons().iter().zip(base.polygons().iter()) {
        assert_eq!(a.vertex_indices, b.vertex_indices);
        assert_eq!(a.neighbors, b.neighbors);
        assert_eq!(a.vertex_count, b.vertex_count);
        assert_eq!(a.area, b.area);
    }
}

#[test]
fn carve_removes_polygons_inside_obstacle() {
    // 5x5 grid; obstacle centered at (2.5, 2.5) with half-extent 0.5 =>
    // exactly covers the middle quad (c=2, r=2). With boundary
    // retriangulation the center quad is consumed (polygon == obstacle
    // footprint up to the SAT epsilon), so the carved mesh has one
    // fewer polygon and no kept polygon's XZ projection contains the
    // obstacle interior.
    let base = flat_quad_grid(5);
    let obstacle = unit_square_at(2.5, 2.5, 0.5);
    let carved = carve_nav_mesh(&base, &[full_height_obstacle(obstacle.clone())], 6);
    let pt = Vec2::new(2.5, 2.5);
    for poly in carved.polygons() {
        let xz = polygon_xz(poly, carved.vertices());
        assert!(
            !point_in_polygon_2d(&xz, pt),
            "kept polygon should not contain obstacle center; verts={:?}",
            xz
        );
    }
    // The carved polygon list must differ from the base in some way:
    // either a polygon was dropped (full-containment case) or the
    // center polygon was replaced by ring slabs (obstacle-inside-
    // polygon case). Both manifest as a polygon count != base.
    assert_ne!(
        carved.polygons().len(),
        base.polygons().len(),
        "carve must perturb the polygon set"
    );
}

#[test]
fn carve_repairs_neighbor_indices() {
    // Carve the center quad with a sub-cell obstacle; the center quad
    // is replaced by a ring of retriangulated slabs (boundary
    // retriangulation) while the four cardinal neighbors stay
    // unchanged. Every adjacency index must point to a valid polygon.
    let base = flat_quad_grid(3);
    let obstacle = unit_square_at(1.5, 1.5, 0.4);
    let carved = carve_nav_mesh(&base, &[full_height_obstacle(obstacle)], 6);
    // Carved set is non-empty and differs from base.
    assert!(!carved.polygons().is_empty());
    assert_ne!(carved.polygons().len(), base.polygons().len());
    for poly in carved.polygons() {
        for &nb in &poly.neighbors[..poly.vertex_count.min(6) as usize] {
            if nb == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            assert!(
                (nb as usize) < carved.polygons().len(),
                "neighbor index {} dangling, kept polygon count {}",
                nb,
                carved.polygons().len()
            );
        }
    }
}

#[test]
fn an_obstacle_carves_floors_within_the_clearance_tolerance_of_its_height() {
    // The floor sits at y = 0. The tolerance reaches past both ends of the
    // obstacle's height range.
    let base = flat_quad_grid(5);
    let carves = |y_min: f32, y_max: f32| {
        let obstacle = ObstacleVolume {
            footprint_xz: unit_square_at(2.5, 2.5, 0.5),
            y_min,
            y_max,
        };
        carve_nav_mesh(&base, &[obstacle], 6).polygons().len() != base.polygons().len()
    };
    assert!(carves(0.5, 2.0), "an obstacle 0.5 m above the floor carves it");
    assert!(!carves(1.5, 3.0), "an obstacle 1.5 m above the floor leaves it");
    assert!(carves(-2.0, -0.5), "a floor 0.5 m above an obstacle's top is carved");
    assert!(!carves(-3.0, -1.5), "a floor 1.5 m above an obstacle's top is kept");
}

#[test]
fn carve_far_away_obstacle_keeps_all_polygons() {
    let base = flat_quad_grid(3);
    let obstacle = unit_square_at(100.0, 100.0, 1.0);
    let carved = carve_nav_mesh(&base, &[full_height_obstacle(obstacle)], 6);
    assert_eq!(carved.polygons().len(), base.polygons().len());
}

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

fn polygon(indices: &[u32]) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..indices.len()].copy_from_slice(indices);
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: indices.len() as u8,
        area: acacia_navigation::area::AREA_WALKABLE,
    }
}

fn outline(polygon: &NavMeshPolygon3D) -> &[u32] {
    &polygon.vertex_indices[..polygon.vertex_count as usize]
}

#[test]
fn t_junction_repair_inserts_the_vertices_on_an_edge_in_order_along_it() {
    // The first edge of the large triangle runs from x = 4 down to x = 0 and
    // passes the two base vertices of the small one.
    let vertices = [
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, -3.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 2.0),
    ];
    let mut polygons = [polygon(&[0, 1, 2]), polygon(&[3, 4, 5])];

    repair_t_junctions(&mut polygons, &vertices);

    assert_eq!(outline(&polygons[0]), [0, 4, 3, 1, 2]);
    assert_eq!(outline(&polygons[1]), [3, 4, 5]);
}

#[test]
fn t_junction_repair_keeps_vertices_at_one_place_on_an_edge_in_index_order() {
    // Vertices 3 and 4 project onto the same point of the edge from vertex 0
    // to vertex 1; vertex 3 lies half a snap distance beside it.
    let vertices = [
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 4.0),
        Vec3::new(-1.0, 0.0, 2.0),
        Vec3::new(2.0005, 0.0, 2.0),
        Vec3::new(2.0, 0.0, 2.0),
        Vec3::new(5.0, 0.0, 2.0),
    ];
    let mut polygons = [polygon(&[0, 1, 2]), polygon(&[3, 4, 5])];

    repair_t_junctions(&mut polygons, &vertices);

    assert_eq!(outline(&polygons[0]), [0, 3, 4, 1, 2]);
}

#[test]
fn t_junction_repair_leaves_a_polygon_that_would_pass_six_vertices() {
    let vertices = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, -3.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
    ];
    let mut polygons = [polygon(&[0, 1, 2]), polygon(&[3, 4, 5, 6])];

    repair_t_junctions(&mut polygons, &vertices);

    assert_eq!(outline(&polygons[0]), [0, 1, 2]);
}

#[test]
fn t_junction_repair_skips_vertices_off_the_edge_or_on_another_floor() {
    // Vertex 3 is beside the edge, vertex 4 a floor above it, vertex 5 past
    // its end.
    let vertices = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, -3.0),
        Vec3::new(1.0, 0.0, 0.01),
        Vec3::new(2.0, 3.0, 0.0),
        Vec3::new(4.5, 0.0, 0.0),
    ];
    let mut polygons = [polygon(&[0, 1, 2]), polygon(&[3, 4, 5])];

    repair_t_junctions(&mut polygons, &vertices);

    assert_eq!(outline(&polygons[0]), [0, 1, 2]);
}

#[test]
fn a_vertex_without_an_x_order_is_tried_against_every_edge() {
    let vertices = [
        Vec3::new(f32::NAN, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(6.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 1.0),
    ];
    let mut polygons = [polygon(&[0, 1, 2]), polygon(&[3, 4, 5])];

    repair_t_junctions(&mut polygons, &vertices);

    assert_eq!(outline(&polygons[0]), [0, 3, 4, 1, 0, 2]);
    assert_eq!(outline(&polygons[1]), [3, 0, 4, 0, 5, 0]);
}

fn snap_vertices(points: &[[f32; 3]]) -> SnapVertices {
    SnapVertices::new(points.iter().copied().map(Vec3::from).collect())
}

#[test]
fn a_vertex_snaps_onto_the_lowest_vertex_within_the_snap_distance_whatever_its_height() {
    let near = 0.4 * VERTEX_SNAP_EPS;
    let mut vertices = snap_vertices(&[
        [5.0, 0.0, 5.0],
        [1.0, 2.0, 1.0],
        [1.0 + near, 7.0, 1.0],
        [1.0, 0.0, 1.0 - near],
    ]);

    assert_eq!(vertices.intern(Vec3::new(1.0 - near, 30.0, 1.0 + near)), 1);
    assert_eq!(vertices.intern(Vec3::new(1.0 + 2.0 * near, -4.0, 1.0)), 1);
    assert_eq!(vertices.intern(Vec3::new(1.0 + 3.0 * near, 0.0, 1.0)), 2);
    assert_eq!(vertices.intern(Vec3::new(1.0, 0.0, 1.0 - 3.0 * near)), 3);
    assert_eq!(vertices.vertices.len(), 4);
}

#[test]
fn a_vertex_snaps_across_every_side_of_its_grid_cell() {
    let cell = SNAP_CELL as f32;
    let near = 0.3 * VERTEX_SNAP_EPS;
    for (index, (side_x, side_z)) in [
        (-1.0, -1.0),
        (-1.0, 0.0),
        (-1.0, 1.0),
        (0.0, -1.0),
        (0.0, 1.0),
        (1.0, -1.0),
        (1.0, 0.0),
        (1.0, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        // A cell corner or edge midpoint, far from the cells of the other rounds.
        let border = Vec3::new(
            (1000.0 * index as f32 + 0.5 + 0.5 * side_x) * cell,
            0.0,
            (0.5 + 0.5 * side_z) * cell,
        );
        let outside = border + Vec3::new(side_x * near, 0.0, side_z * near);
        let inside = border - Vec3::new(side_x * near, 0.0, side_z * near);
        assert_ne!(
            SnapVertices::cell(outside),
            SnapVertices::cell(inside),
            "side {side_x}, {side_z}"
        );
        let mut vertices = snap_vertices(&[[-50.0, 0.0, -50.0], outside.to_array()]);

        assert_eq!(vertices.intern(inside), 1, "side {side_x}, {side_z}");
    }
}

#[test]
fn a_vertex_past_the_snap_distance_is_appended_and_found_by_the_next() {
    let mut vertices = snap_vertices(&[[1.0, 0.0, 1.0]]);
    let apart = Vec3::new(1.0 + 1.5 * VERTEX_SNAP_EPS, 3.0, 1.0);

    assert_eq!(vertices.intern(apart), 1);
    assert_eq!(vertices.vertices[1], apart);
    assert_eq!(vertices.intern(apart + Vec3::new(0.0, 9.0, 0.2 * VERTEX_SNAP_EPS)), 1);
    assert_eq!(vertices.intern(Vec3::new(1.0, 0.0, 1.0 - 1.5 * VERTEX_SNAP_EPS)), 2);
    assert_eq!(vertices.vertices.len(), 3);
}

#[test]
fn a_vertex_snaps_by_distance_and_not_by_each_axis() {
    let step = 0.8 * VERTEX_SNAP_EPS;
    let mut vertices = snap_vertices(&[[1.0, 0.0, 1.0]]);

    assert_eq!(vertices.intern(Vec3::new(1.0 + step, 0.0, 1.0 + step)), 1);
    assert_eq!(vertices.intern(Vec3::new(1.0 - step, 0.0, 1.0)), 0);
    assert_eq!(vertices.intern(Vec3::new(1.0, 0.0, 1.0 - step)), 0);
}

#[test]
fn a_vertex_that_is_not_a_number_snaps_onto_nothing() {
    let mut vertices = snap_vertices(&[[0.0, 0.0, 0.0]]);

    assert_eq!(vertices.intern(Vec3::new(f32::NAN, 0.0, 0.0)), 1);
    assert_eq!(vertices.intern(Vec3::new(f32::NAN, 0.0, 0.0)), 2);
    assert_eq!(vertices.intern(Vec3::new(0.0, 0.0, 0.0)), 0);
}
