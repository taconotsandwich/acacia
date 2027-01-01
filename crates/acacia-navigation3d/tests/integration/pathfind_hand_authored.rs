//! Integration tests for pathfinding against hand-authored navmeshes. Builds
//! a few small but realistic mesh layouts (flat grid, road/grass costs,
//! disconnected islands) and exercises `NavMeshQuery3D::find_path`,
//! `is_reachable`, and `sample_position` against them.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::{AREA_NOT_WALKABLE, AREA_WALKABLE};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use glam::Vec3;

const ROAD_AREA: u8 = 3;
const GRASS_AREA: u8 = 4;

/// Build a flat grid navmesh on the XZ plane at y=0. The grid spans
/// `[0, width] x [0, depth]` in cells of unit length. Each cell becomes two
/// triangles. All polygons are tagged `AREA_WALKABLE`.
fn flat_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    flat_grid_nav_mesh_with_area_fn(width, depth, |_, _| AREA_WALKABLE)
}

/// Build a flat grid navmesh, calling `area_fn(col, row)` to determine the
/// area assigned to each cell. Both triangles in the cell receive the same
/// area.
fn flat_grid_nav_mesh_with_area_fn<F>(width: usize, depth: usize, mut area_fn: F) -> NavMesh3D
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
    let triangle_idx = |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let cell_area = area_fn(c, r);

            // Lower triangle (c, r), (c+1, r), (c, r+1).
            // Neighbors of t_a:
            //   edge 0 (c, r)->(c+1, r): south side. If r > 0, neighbor is t_b of cell below.
            //   edge 1 (c+1, r)->(c, r+1): diagonal. Neighbor is t_b of this cell.
            //   edge 2 (c, r+1)->(c, r): west side. If c > 0, neighbor is t_b of cell to the west.
            let mut t_a_neighbors = [NavMeshPolygon3D::SENTINEL; 6];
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
            let mut t_b_neighbors = [NavMeshPolygon3D::SENTINEL; 6];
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

    build_nav_mesh(vertices, polys, area_ids)
}

/// Build a 5x5 grid with the middle column (x in [2, 3]) tagged as Road
/// (area 3) and everything else as Grass (area 4).
fn road_grass_nav_mesh() -> NavMesh3D {
    flat_grid_nav_mesh_with_area_fn(5, 5, |col, _row| if col == 2 { ROAD_AREA } else { GRASS_AREA })
}

/// Two 2x2 grids with no shared edge, placed at (0,0)-(2,2) and (10,0)-(12,2).
fn disconnected_islands_nav_mesh() -> NavMesh3D {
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

    let mut polys: Vec<NavMeshPolygon3D> = Vec::new();
    let mut area_ids: Vec<u8> = Vec::new();

    let push_grid =
        |polys: &mut Vec<NavMeshPolygon3D>, area_ids: &mut Vec<u8>, vertex_offset: u32, poly_base: usize| {
            let cols = 3_usize;
            let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 + vertex_offset };
            let local_tri = |c: usize, r: usize, kind: usize| -> u32 { (poly_base + (r * 2 + c) * 2 + kind) as u32 };
            for r in 0..2 {
                for c in 0..2 {
                    let mut t_a_n = [NavMeshPolygon3D::SENTINEL; 6];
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

                    let mut t_b_n = [NavMeshPolygon3D::SENTINEL; 6];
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

    build_nav_mesh(vertices, polys, area_ids)
}

fn build_nav_mesh(vertices: Vec<Vec3>, polys: Vec<NavMeshPolygon3D>, area_ids: Vec<u8>) -> NavMesh3D {
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = acacia_navigation3d::NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

#[test]
fn find_path_on_flat_grid_returns_smoothed_waypoints() {
    let mesh = flat_grid_nav_mesh(10, 10);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(8.5, 0.0, 8.5);
    let path = query.find_path(start, goal);
    assert!(!path.waypoints().is_empty(), "expected non-empty path");
    let first = path.waypoints().first().unwrap();
    let last = path.waypoints().last().unwrap();
    assert!(
        first.distance(start.to_script()) < 0.5,
        "first waypoint not near start: {first:?}"
    );
    assert!(
        last.distance(goal.to_script()) < 0.5,
        "last waypoint not near goal: {last:?}"
    );
    for wp in path.waypoints() {
        assert!(wp.y.abs() < 1e-4, "waypoint not on plane: {wp:?}");
    }
}

#[test]
fn find_path_routes_around_impassable_strip() {
    // 5x5 grid where row 2 (z in [2, 3]) is marked NotWalkable.
    let mesh = flat_grid_nav_mesh_with_area_fn(
        5,
        5,
        |_col, row| {
            if row == 2 { AREA_NOT_WALKABLE } else { AREA_WALKABLE }
        },
    );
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
    let mesh = road_grass_nav_mesh();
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
    let mesh = disconnected_islands_nav_mesh();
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
fn find_path_with_start_off_nav_mesh_returns_empty() {
    let mesh = flat_grid_nav_mesh(5, 5);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(-100.0, 0.0, -100.0), Vec3::new(2.0, 0.0, 2.0));
    assert!(path.is_empty());
}

#[test]
fn is_reachable_matches_find_path_completeness() {
    let mesh = flat_grid_nav_mesh(5, 5);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let cases = [
        (Vec3::new(0.5, 0.0, 0.5), Vec3::new(4.5, 0.0, 4.5), true),
        (Vec3::new(0.5, 0.0, 0.5), Vec3::new(-50.0, 0.0, -50.0), false),
    ];
    for (start, goal, expected) in cases {
        let reachable = query.is_reachable(start, goal);
        assert_eq!(reachable, expected, "is_reachable mismatch for ({start:?} -> {goal:?})");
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
    let mesh = flat_grid_nav_mesh(10, 10);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let hit = query
        .sample_position(Vec3::new(5.5, 5.0, 5.5), 6.0)
        .expect("expected a hit on the grid");
    assert!(hit.position.y.abs() < 1e-3);
    assert!((hit.position.x - 5.5).abs() < 1e-3);
    assert!((hit.position.z - 5.5).abs() < 1e-3);
}

#[test]
fn find_path_with_all_sub_unit_area_costs_matches_independent_dijkstra() {
    use std::cmp::Ordering;
    use std::collections::BinaryHeap;

    const WIDTH: usize = 9;
    const DEPTH: usize = 5;
    const BLOCKED_AREA: u8 = 1;
    const DIRECT_AREA: u8 = 3;
    const DETOUR_AREA: u8 = 4;
    const TERMINAL_AREA: u8 = 5;
    const DIRECT_COST: f32 = 0.2;
    const DETOUR_COST: f32 = 0.01;
    const TERMINAL_COST: f32 = 0.2;
    const COST_TOLERANCE: f32 = 1.0e-6;
    const START: Vec3 = Vec3::new(0.2, 0.0, 2.2);
    const GOAL: Vec3 = Vec3::new(8.8, 0.0, 2.8);

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Route {
        Direct,
        UpperDetour,
    }

    #[derive(Clone, Copy)]
    enum RouteFilter {
        All,
        Only(Route),
    }

    #[derive(Clone, Copy)]
    struct QueueEntry {
        cost: f32,
        polygon: u32,
    }

    impl PartialEq for QueueEntry {
        fn eq(&self, other: &Self) -> bool {
            self.cost.to_bits() == other.cost.to_bits() && self.polygon == other.polygon
        }
    }

    impl Eq for QueueEntry {}

    impl Ord for QueueEntry {
        fn cmp(&self, other: &Self) -> Ordering {
            other
                .cost
                .total_cmp(&self.cost)
                .then_with(|| other.polygon.cmp(&self.polygon))
        }
    }

    impl PartialOrd for QueueEntry {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    let area_cost = |area: u8| match area {
        DIRECT_AREA => DIRECT_COST,
        DETOUR_AREA => DETOUR_COST,
        TERMINAL_AREA => TERMINAL_COST,
        _ => 0.0,
    };

    let filter_allows = |filter: RouteFilter, area: u8| match filter {
        RouteFilter::All => area_cost(area) > 0.0,
        RouteFilter::Only(Route::Direct) => matches!(area, DIRECT_AREA | TERMINAL_AREA),
        RouteFilter::Only(Route::UpperDetour) => matches!(area, DETOUR_AREA | TERMINAL_AREA),
    };

    let cross_xz = |a: Vec3, b: Vec3, p: Vec3| (b.x - a.x) * (p.z - a.z) - (b.z - a.z) * (p.x - a.x);
    let contains_xz = |mesh: &NavMesh3D, poly: &NavMeshPolygon3D, point: Vec3| {
        if poly.vertex_count != 3 {
            return false;
        }
        let [a, b, c] = [
            mesh.vertices()[poly.vertex_indices[0] as usize],
            mesh.vertices()[poly.vertex_indices[1] as usize],
            mesh.vertices()[poly.vertex_indices[2] as usize],
        ];
        let s1 = cross_xz(a, b, point);
        let s2 = cross_xz(b, c, point);
        let s3 = cross_xz(c, a, point);
        !(s1 < 0.0 || s2 < 0.0 || s3 < 0.0) || !(s1 > 0.0 || s2 > 0.0 || s3 > 0.0)
    };
    let find_poly = |mesh: &NavMesh3D, point: Vec3| {
        let mut found = mesh
            .polygons()
            .iter()
            .enumerate()
            .filter(|(_, poly)| contains_xz(mesh, poly, point))
            .map(|(idx, _)| idx as u32)
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1, "expected unique polygon at {point:?}, got {found:?}");
        found.pop().unwrap()
    };

    let mesh = Arc::new(flat_grid_nav_mesh_with_area_fn(WIDTH, DEPTH, |col, row| {
        match (col, row) {
            (0 | 8, 2) => TERMINAL_AREA,
            (1..=7, 2) => DIRECT_AREA,
            (0 | 8, 3) | (_, 4) => DETOUR_AREA,
            _ => BLOCKED_AREA,
        }
    }));

    let start_poly = find_poly(&mesh, START);
    let goal_poly = find_poly(&mesh, GOAL);

    let oracle_pos = |polygon: u32| -> Vec3 {
        if polygon == start_poly {
            return START;
        }
        if polygon == goal_poly {
            return GOAL;
        }
        let poly = &mesh.polygons()[polygon as usize];
        let sum: Vec3 = poly
            .vertex_indices
            .iter()
            .take(poly.vertex_count as usize)
            .map(|&v| mesh.vertices()[v as usize])
            .sum();
        sum / f32::from(poly.vertex_count)
    };

    let dijkstra = |filter: RouteFilter| -> (Vec<u32>, f32) {
        let polys = mesh.polygons();
        let mut dist = vec![f32::INFINITY; polys.len()];
        let mut prev = vec![None; polys.len()];
        let mut heap = BinaryHeap::new();
        dist[start_poly as usize] = 0.0;
        heap.push(QueueEntry {
            cost: 0.0,
            polygon: start_poly,
        });
        while let Some(cur) = heap.pop() {
            let ci = cur.polygon as usize;
            if cur.cost > dist[ci] {
                continue;
            }
            if cur.polygon == goal_poly {
                let mut corridor = vec![goal_poly];
                let mut walk = goal_poly;
                while walk != start_poly {
                    walk = prev[walk as usize].unwrap();
                    corridor.push(walk);
                }
                corridor.reverse();
                return (corridor, cur.cost);
            }
            let cur_pos = oracle_pos(cur.polygon);
            for &neighbor in polys[ci].neighbors.iter().filter(|&&n| n != NavMeshPolygon3D::SENTINEL) {
                let Some(npoly) = polys.get(neighbor as usize) else {
                    continue;
                };
                if !filter_allows(filter, npoly.area) {
                    continue;
                }
                let next_cost = cur.cost + cur_pos.distance(oracle_pos(neighbor)) * area_cost(npoly.area);
                if next_cost < dist[neighbor as usize] {
                    dist[neighbor as usize] = next_cost;
                    prev[neighbor as usize] = Some(cur.polygon);
                    heap.push(QueueEntry {
                        cost: next_cost,
                        polygon: neighbor,
                    });
                }
            }
        }
        panic!("no Dijkstra path found");
    };

    let (min_corridor, min_cost) = dijkstra(RouteFilter::All);
    let (_, direct_cost) = dijkstra(RouteFilter::Only(Route::Direct));
    let (_, detour_cost) = dijkstra(RouteFilter::Only(Route::UpperDetour));
    assert!(
        min_corridor
            .iter()
            .any(|&poly| mesh.polygons()[poly as usize].area == DETOUR_AREA)
    );
    assert!((min_cost - detour_cost).abs() <= COST_TOLERANCE);
    assert!(detour_cost < direct_cost);

    let mut query = NavMeshQuery3D::new(Arc::clone(&mesh));
    query.set_area_cost(BLOCKED_AREA, 0.0);
    query.set_area_cost(DIRECT_AREA, DIRECT_COST);
    query.set_area_cost(DETOUR_AREA, DETOUR_COST);
    query.set_area_cost(TERMINAL_AREA, TERMINAL_COST);

    let path = query.find_path(START, GOAL);
    assert!(path.is_complete(), "sub-unit query must produce a complete path");
    let selected_route = if path.waypoints().iter().any(|w| w.z >= 3.0) {
        Route::UpperDetour
    } else {
        Route::Direct
    };
    assert_eq!(selected_route, Route::UpperDetour);
    let (_, selected_cost) = dijkstra(RouteFilter::Only(selected_route));
    assert!(
        (selected_cost - min_cost).abs() <= COST_TOLERANCE,
        "selected cost {selected_cost} diverged from Dijkstra minimum {min_cost}"
    );
}
