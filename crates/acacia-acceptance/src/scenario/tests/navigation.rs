use std::{cmp::Ordering, collections::BinaryHeap, sync::Arc};

use acacia_navigation::{
    navmesh::{NavMesh, NavMeshPolygon},
    query::NavMeshQuery,
    NavBvh,
};
use glam::Vec3;

const WIDTH: usize = 9;
const DEPTH: usize = 5;
const BLOCKED_AREA: u8 = 1;
const DIRECT_AREA: u8 = 3;
const DETOUR_AREA: u8 = 4;
const TERMINAL_AREA: u8 = 5;
const DIRECT_COST: f32 = 0.2;
const DETOUR_COST: f32 = 0.01;
const TERMINAL_COST: f32 = 0.2;
const START: Vec3 = Vec3::new(0.2, 0.0, 2.2);
const GOAL: Vec3 = Vec3::new(8.8, 0.0, 2.8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Route {
    Direct,
    UpperDetour,
}

impl Route {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::UpperDetour => "upper-detour",
        }
    }
}

#[derive(Clone, Debug)]
struct DijkstraResult {
    corridor: Vec<u32>,
    cost: f32,
}

#[derive(Clone, Copy, Debug)]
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

#[test]
fn public_navigation_query_matches_independent_dijkstra_with_sub_unit_area_costs() {
    let mesh = Arc::new(reviewed_two_route_mesh());
    let mut query = NavMeshQuery::new(Arc::clone(&mesh));
    query.set_area_cost(BLOCKED_AREA, 0.0);
    query.set_area_cost(DIRECT_AREA, DIRECT_COST);
    query.set_area_cost(DETOUR_AREA, DETOUR_COST);
    query.set_area_cost(TERMINAL_AREA, TERMINAL_COST);

    let start_polygon = query
        .find_nearest_poly(START, Vec3::splat(0.01))
        .expect("reviewed start lies on the terminal polygon")
        .0;
    let goal_polygon = query
        .find_nearest_poly(GOAL, Vec3::splat(0.01))
        .expect("reviewed goal lies on the terminal polygon")
        .0;
    let oracle = independent_dijkstra(&mesh, start_polygon, goal_polygon, RouteFilter::All)
        .expect("the reviewed graph has a Dijkstra route");
    let expected_route = corridor_route(&mesh, &oracle.corridor);
    let public_path = query.find_path(START, GOAL);
    assert!(
        public_path.is_complete(),
        "public navigation query did not reach the reviewed goal: {:?}",
        public_path.waypoints()
    );
    let selected_route = waypoint_route(public_path.waypoints());
    let selected = independent_dijkstra(
        &mesh,
        start_polygon,
        goal_polygon,
        RouteFilter::Only(selected_route),
    )
    .expect("the public waypoint route must identify one reviewed graph branch");

    assert!(
        selected_route == expected_route && (selected.cost - oracle.cost).abs() <= 1.0e-6,
        "public navigation query selected `{}` with independently accumulated cost {:.9}; \
         independent Dijkstra selected `{}` with cost {:.9}; public waypoints={:?}; \
         public geometric length={:.9}; selected corridor={:?}; Dijkstra corridor={:?}",
        selected_route.as_str(),
        selected.cost,
        expected_route.as_str(),
        oracle.cost,
        public_path.waypoints(),
        public_path.total_length(),
        selected.corridor,
        oracle.corridor,
    );
}

#[derive(Clone, Copy)]
enum RouteFilter {
    All,
    Only(Route),
}

impl RouteFilter {
    fn allows(self, area: u8) -> bool {
        match self {
            Self::All => reviewed_area_cost(area) > 0.0,
            Self::Only(Route::Direct) => matches!(area, DIRECT_AREA | TERMINAL_AREA),
            Self::Only(Route::UpperDetour) => matches!(area, DETOUR_AREA | TERMINAL_AREA),
        }
    }
}

fn independent_dijkstra(
    mesh: &NavMesh,
    start_polygon: u32,
    goal_polygon: u32,
    filter: RouteFilter,
) -> Option<DijkstraResult> {
    let polygons = mesh.polygons();
    let mut distance = vec![f32::INFINITY; polygons.len()];
    let mut predecessor = vec![None; polygons.len()];
    let mut queue = BinaryHeap::new();
    distance[start_polygon as usize] = 0.0;
    queue.push(QueueEntry {
        cost: 0.0,
        polygon: start_polygon,
    });

    while let Some(current) = queue.pop() {
        let current_index = current.polygon as usize;
        if current.cost > distance[current_index] {
            continue;
        }
        if current.polygon == goal_polygon {
            return Some(DijkstraResult {
                corridor: reconstruct_corridor(&predecessor, start_polygon, goal_polygon),
                cost: current.cost,
            });
        }
        let current_position = oracle_position(mesh, current.polygon, start_polygon, goal_polygon);
        for neighbor in active_neighbors(&polygons[current_index]) {
            let neighbor_index = neighbor as usize;
            let Some(polygon) = polygons.get(neighbor_index) else {
                continue;
            };
            if !filter.allows(polygon.area) {
                continue;
            }
            let neighbor_position = oracle_position(mesh, neighbor, start_polygon, goal_polygon);
            let candidate = current.cost
                + current_position.distance(neighbor_position) * reviewed_area_cost(polygon.area);
            if candidate < distance[neighbor_index] {
                distance[neighbor_index] = candidate;
                predecessor[neighbor_index] = Some(current.polygon);
                queue.push(QueueEntry {
                    cost: candidate,
                    polygon: neighbor,
                });
            }
        }
    }
    None
}

fn reconstruct_corridor(
    predecessor: &[Option<u32>],
    start_polygon: u32,
    goal_polygon: u32,
) -> Vec<u32> {
    let mut corridor = vec![goal_polygon];
    let mut current = goal_polygon;
    while current != start_polygon {
        current = predecessor[current as usize]
            .expect("a completed Dijkstra result has a predecessor chain");
        corridor.push(current);
    }
    corridor.reverse();
    corridor
}

fn oracle_position(mesh: &NavMesh, polygon: u32, start_polygon: u32, goal_polygon: u32) -> Vec3 {
    if polygon == start_polygon {
        return START;
    }
    if polygon == goal_polygon {
        return GOAL;
    }
    let polygon = &mesh.polygons()[polygon as usize];
    let mut sum = Vec3::ZERO;
    for vertex in polygon
        .vertex_indices
        .iter()
        .take(polygon.vertex_count as usize)
    {
        sum += mesh.vertices()[*vertex as usize];
    }
    sum / f32::from(polygon.vertex_count)
}

fn active_neighbors(polygon: &NavMeshPolygon) -> impl Iterator<Item = u32> + '_ {
    polygon
        .neighbors
        .iter()
        .copied()
        .filter(|neighbor| *neighbor != NavMeshPolygon::SENTINEL)
}

fn reviewed_area_cost(area: u8) -> f32 {
    match area {
        BLOCKED_AREA => 0.0,
        DIRECT_AREA => DIRECT_COST,
        DETOUR_AREA => DETOUR_COST,
        TERMINAL_AREA => TERMINAL_COST,
        _ => 0.0,
    }
}

fn corridor_route(mesh: &NavMesh, corridor: &[u32]) -> Route {
    if corridor
        .iter()
        .any(|polygon| mesh.polygons()[*polygon as usize].area == DETOUR_AREA)
    {
        Route::UpperDetour
    } else {
        Route::Direct
    }
}

fn waypoint_route(waypoints: &[Vec3]) -> Route {
    if waypoints.iter().any(|waypoint| waypoint.z >= 3.0) {
        Route::UpperDetour
    } else {
        Route::Direct
    }
}

fn reviewed_two_route_mesh() -> NavMesh {
    let columns = WIDTH + 1;
    let rows = DEPTH + 1;
    let vertices = (0..rows)
        .flat_map(|row| (0..columns).map(move |column| Vec3::new(column as f32, 0.0, row as f32)))
        .collect::<Vec<_>>();
    let mut polygons = Vec::with_capacity(WIDTH * DEPTH * 2);
    let mut area_ids = Vec::with_capacity(WIDTH * DEPTH * 2);
    for row in 0..DEPTH {
        for column in 0..WIDTH {
            let area = reviewed_cell_area(column, row);
            push_cell_polygons(&mut polygons, column, row, area);
            area_ids.extend([area, area]);
        }
    }
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polygons, area_ids, bvh);
    mesh
}

fn reviewed_cell_area(column: usize, row: usize) -> u8 {
    match (column, row) {
        (0 | 8, 2) => TERMINAL_AREA,
        (1..=7, 2) => DIRECT_AREA,
        (0 | 8, 3) | (_, 4) => DETOUR_AREA,
        _ => BLOCKED_AREA,
    }
}

fn push_cell_polygons(polygons: &mut Vec<NavMeshPolygon>, column: usize, row: usize, area: u8) {
    let columns = WIDTH + 1;
    let vertex = |column: usize, row: usize| (row * columns + column) as u32;
    let triangle =
        |column: usize, row: usize, upper: usize| ((row * WIDTH + column) * 2 + upper) as u32;
    let mut lower_neighbors = [NavMeshPolygon::SENTINEL; 6];
    if row > 0 {
        lower_neighbors[0] = triangle(column, row - 1, 1);
    }
    lower_neighbors[1] = triangle(column, row, 1);
    if column > 0 {
        lower_neighbors[2] = triangle(column - 1, row, 1);
    }
    polygons.push(triangle_polygon(
        [
            vertex(column, row),
            vertex(column + 1, row),
            vertex(column, row + 1),
        ],
        lower_neighbors,
        area,
    ));

    let mut upper_neighbors = [NavMeshPolygon::SENTINEL; 6];
    if column + 1 < WIDTH {
        upper_neighbors[0] = triangle(column + 1, row, 0);
    }
    if row + 1 < DEPTH {
        upper_neighbors[1] = triangle(column, row + 1, 0);
    }
    upper_neighbors[2] = triangle(column, row, 0);
    polygons.push(triangle_polygon(
        [
            vertex(column + 1, row),
            vertex(column + 1, row + 1),
            vertex(column, row + 1),
        ],
        upper_neighbors,
        area,
    ));
}

fn triangle_polygon(vertices: [u32; 3], neighbors: [u32; 6], area: u8) -> NavMeshPolygon {
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[..3].copy_from_slice(&vertices);
    NavMeshPolygon {
        vertex_indices,
        neighbors,
        vertex_count: 3,
        area,
    }
}
