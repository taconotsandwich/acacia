//! Integration tests for pathfinding against hand-authored navmeshes. Builds
//! a few small but realistic mesh layouts (flat grid, road/grass costs,
//! disconnected islands) and exercises `NavMeshQuery3D::find_path`,
//! `is_reachable`, and `sample_position` against them.

use std::sync::Arc;

use acacia_navigation_core::area::{AREA_NOT_WALKABLE, AREA_WALKABLE};
use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
use acacia_navigation_core::query::NavMeshQuery3D;
use glam::Vec3;

const ROAD_AREA: u8 = 3;
const GRASS_AREA: u8 = 4;

/// Build a flat grid navmesh on the XZ plane at y=0. The grid spans
/// `[0, width] x [0, depth]` in cells of unit length. Each cell becomes two
/// triangles. All polygons are tagged `AREA_WALKABLE`.
fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh3D {
    flat_grid_navmesh_with_area_fn(width, depth, |_, _| AREA_WALKABLE)
}

/// Build a flat grid navmesh, calling `area_fn(col, row)` to determine the
/// area assigned to each cell. Both triangles in the cell receive the same
/// area.
fn flat_grid_navmesh_with_area_fn<F>(width: usize, depth: usize, mut area_fn: F) -> NavMesh3D
where
    F: FnMut(usize, usize) -> u8,
{
    let cols = width + 1;
    let rows = depth + 1;
    // Vertices in row-major order: vertex at (col, row) is at index row*cols + col.
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };

    // For each grid cell at (c, r), emit two triangles:
    //   t_a (lower-left): vertices (c, r), (c+1, r), (c, r+1)
    //   t_b (upper-right): vertices (c+1, r), (c+1, r+1), (c, r+1)
    // Their shared edge is (c+1, r) - (c, r+1). Each triangle is the lower or
    // upper triangle of the cell.
    //
    // Index per cell = (r * width + c). Triangle index = cell_idx * 2 (+0 or +1).
    let triangle_idx =
        |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let cell_area = area_fn(c, r);

            // Lower triangle (c, r), (c+1, r), (c, r+1).
            // Neighbors of t_a:
            //   edge 0 (c, r)->(c+1, r): south side. If r > 0, neighbor is t_b of cell below.
            //   edge 1 (c+1, r)->(c, r+1): diagonal. Neighbor is t_b of this cell.
            //   edge 2 (c, r+1)->(c, r): west side. If c > 0, neighbor is t_b of cell to the west.
            let mut t_a_neighbors = [NavMeshPolygon::SENTINEL; 6];
            if r > 0 {
                t_a_neighbors[0] = triangle_idx(c, r - 1, 1);
            }
            t_a_neighbors[1] = triangle_idx(c, r, 1);
            if c > 0 {
                t_a_neighbors[2] = triangle_idx(c - 1, r, 1);
            }
            polys.push(make_triangle(
                [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                [t_a_neighbors[0], t_a_neighbors[1], t_a_neighbors[2]],
                cell_area,
            ));
            area_ids.push(cell_area);

            // Upper triangle (c+1, r), (c+1, r+1), (c, r+1).
            //   edge 0 (c+1, r)->(c+1, r+1): east side. If c+1 < width, neighbor is t_a of cell east.
            //   edge 1 (c+1, r+1)->(c, r+1): north side. If r+1 < depth, neighbor is t_a of cell north.
            //   edge 2 (c, r+1)->(c+1, r): diagonal. Neighbor is t_a of this cell.
            let mut t_b_neighbors = [NavMeshPolygon::SENTINEL; 6];
            if c + 1 < width {
                t_b_neighbors[0] = triangle_idx(c + 1, r, 0);
            }
            if r + 1 < depth {
                t_b_neighbors[1] = triangle_idx(c, r + 1, 0);
            }
            t_b_neighbors[2] = triangle_idx(c, r, 0);
            polys.push(make_triangle(
                [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                [t_b_neighbors[0], t_b_neighbors[1], t_b_neighbors[2]],
                cell_area,
            ));
            area_ids.push(cell_area);
        }
    }

    build_navmesh(vertices, polys, area_ids)
}

/// Build a 5x5 grid with the middle column (x in [2, 3]) tagged as Road
/// (area 3) and everything else as Grass (area 4).
fn road_grass_navmesh() -> NavMesh3D {
    flat_grid_navmesh_with_area_fn(
        5,
        5,
        |col, _row| {
            if col == 2 {
                ROAD_AREA
            } else {
                GRASS_AREA
            }
        },
    )
}

/// Two 2x2 grids with no shared edge, placed at (0,0)-(2,2) and (10,0)-(12,2).
fn disconnected_islands_navmesh() -> NavMesh3D {
    let cols_a = 3;
    let rows_a = 3;
    let mut vertices: Vec<Vec3> = Vec::new();
    for r in 0..rows_a {
        for c in 0..cols_a {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    // Second island shifted to (+10, 0, 0).
    let offset = vertices.len() as u32;
    for r in 0..rows_a {
        for c in 0..cols_a {
            vertices.push(Vec3::new(10.0 + c as f32, 0.0, r as f32));
        }
    }

    let mut polys: Vec<NavMeshPolygon> = Vec::new();
    let mut area_ids: Vec<u8> = Vec::new();

    let push_grid = |polys: &mut Vec<NavMeshPolygon>,
                     area_ids: &mut Vec<u8>,
                     vertex_offset: u32,
                     poly_base: usize| {
        let cols = 3_usize;
        let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 + vertex_offset };
        let local_tri = |c: usize, r: usize, kind: usize| -> u32 {
            (poly_base + (r * 2 + c) * 2 + kind) as u32
        };
        for r in 0..2 {
            for c in 0..2 {
                let mut t_a_n = [NavMeshPolygon::SENTINEL; 6];
                if r > 0 {
                    t_a_n[0] = local_tri(c, r - 1, 1);
                }
                t_a_n[1] = local_tri(c, r, 1);
                if c > 0 {
                    t_a_n[2] = local_tri(c - 1, r, 1);
                }
                polys.push(make_triangle(
                    [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                    [t_a_n[0], t_a_n[1], t_a_n[2]],
                    AREA_WALKABLE,
                ));
                area_ids.push(AREA_WALKABLE);

                let mut t_b_n = [NavMeshPolygon::SENTINEL; 6];
                if c + 1 < 2 {
                    t_b_n[0] = local_tri(c + 1, r, 0);
                }
                if r + 1 < 2 {
                    t_b_n[1] = local_tri(c, r + 1, 0);
                }
                t_b_n[2] = local_tri(c, r, 0);
                polys.push(make_triangle(
                    [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                    [t_b_n[0], t_b_n[1], t_b_n[2]],
                    AREA_WALKABLE,
                ));
                area_ids.push(AREA_WALKABLE);
            }
        }
    };

    push_grid(&mut polys, &mut area_ids, 0, 0);
    let island_b_base = polys.len();
    push_grid(&mut polys, &mut area_ids, offset, island_b_base);

    build_navmesh(vertices, polys, area_ids)
}

fn build_navmesh(vertices: Vec<Vec3>, polys: Vec<NavMeshPolygon>, area_ids: Vec<u8>) -> NavMesh3D {
    let mut mesh = NavMesh3D::new(0);
    let bvh = acacia_navigation_core::NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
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

#[test]
fn find_path_on_flat_grid_returns_smoothed_waypoints() {
    let mesh = flat_grid_navmesh(10, 10);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(8.5, 0.0, 8.5);
    let path = query.find_path(start, goal);
    assert!(!path.waypoints().is_empty(), "expected non-empty path");
    let first = path.waypoints().first().unwrap();
    let last = path.waypoints().last().unwrap();
    assert!(
        first.distance(start) < 0.5,
        "first waypoint not near start: {first:?}"
    );
    assert!(
        last.distance(goal) < 0.5,
        "last waypoint not near goal: {last:?}"
    );
    for wp in path.waypoints() {
        assert!(wp.y.abs() < 1e-4, "waypoint not on plane: {wp:?}");
    }
}

#[test]
fn find_path_routes_around_impassable_strip() {
    // 5x5 grid where row 2 (z in [2, 3]) is marked NotWalkable.
    let mesh = flat_grid_navmesh_with_area_fn(5, 5, |_col, row| {
        if row == 2 {
            AREA_NOT_WALKABLE
        } else {
            AREA_WALKABLE
        }
    });
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(4.5, 0.0, 4.5);
    let path = query.find_path(start, goal);
    // The wall sits at z in [2,3]; an impassable wall completely separates the
    // top and bottom halves, so the path should NOT exist.
    assert!(
        !path.is_complete() || path.waypoints().is_empty(),
        "expected blocked path, got {:?}",
        path.waypoints()
    );
}

#[test]
fn find_path_prefers_road_over_grass() {
    let mesh = road_grass_navmesh();
    let mut query = NavMeshQuery3D::new(Arc::new(mesh));
    query.set_area_cost(ROAD_AREA, 0.5);
    query.set_area_cost(GRASS_AREA, 5.0);
    // Start at (1.5, 0, 0.5), goal at (1.5, 0, 4.5). The grass path goes
    // straight along x=1.5; the road path detours through x in [2, 3].
    let start = Vec3::new(1.5, 0.0, 0.5);
    let goal = Vec3::new(1.5, 0.0, 4.5);
    let path = query.find_path(start, goal);
    assert!(path.is_complete(), "expected a complete path");
    // Some waypoint should sit on the road column (x in [2, 3]).
    let on_road = path.waypoints().iter().any(|w| (2.0..=3.0).contains(&w.x));
    assert!(
        on_road,
        "expected path to detour through road column, got {:?}",
        path.waypoints()
    );
}

#[test]
fn find_path_returns_empty_for_disconnected_island() {
    let mesh = disconnected_islands_navmesh();
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(10.5, 0.0, 0.5);
    let path = query.find_path(start, goal);
    assert!(
        path.waypoints().is_empty(),
        "expected empty path for disconnected islands"
    );
    assert!(!path.is_complete());
}

#[test]
fn find_path_with_start_off_navmesh_returns_empty() {
    let mesh = flat_grid_navmesh(5, 5);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(-100.0, 0.0, -100.0), Vec3::new(2.0, 0.0, 2.0));
    assert!(path.is_empty());
}

#[test]
fn is_reachable_matches_find_path_completeness() {
    let mesh = flat_grid_navmesh(5, 5);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let cases = [
        (Vec3::new(0.5, 0.0, 0.5), Vec3::new(4.5, 0.0, 4.5), true),
        (
            Vec3::new(0.5, 0.0, 0.5),
            Vec3::new(-50.0, 0.0, -50.0),
            false,
        ),
    ];
    for (start, goal, expected) in cases {
        let reachable = query.is_reachable(start, goal);
        assert_eq!(
            reachable, expected,
            "is_reachable mismatch for ({start:?} -> {goal:?})"
        );
        if expected {
            let path = query.find_path(start, goal);
            assert!(
                path.is_complete(),
                "find_path should produce a complete path when is_reachable says true"
            );
        }
    }
}

#[test]
fn sample_position_finds_nearest_poly_on_grid() {
    let mesh = flat_grid_navmesh(10, 10);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let hit = query
        .sample_position(Vec3::new(5.5, 5.0, 5.5), 6.0)
        .expect("expected a hit on the grid");
    assert!(hit.position.y.abs() < 1e-3);
    assert!((hit.position.x - 5.5).abs() < 1e-3);
    assert!((hit.position.z - 5.5).abs() < 1e-3);
}
