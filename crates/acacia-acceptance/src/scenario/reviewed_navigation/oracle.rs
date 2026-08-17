use std::{cmp::Ordering, collections::BinaryHeap};

use acacia_navigation_core::{
    navmesh::{NavMesh3D, NavMeshPolygon},
    query::NavMeshQuery3D,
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
const COST_TOLERANCE: f32 = 1.0e-6;
const START: Vec3 = Vec3::new(0.2, 0.0, 2.2);
const GOAL: Vec3 = Vec3::new(8.8, 0.0, 2.8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum Route {
    Direct,
    UpperDetour,
}

impl Route {
    pub(in crate::scenario) const fn as_str(self) -> &'static str {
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

#[derive(Clone, Debug)]
pub(in crate::scenario) struct NavigationObservation {
    complete: bool,
    waypoints: Vec<Vec3>,
    geometric_length: f32,
    selected_route: Route,
    selected: Option<DijkstraResult>,
    expected_route: Route,
    expected: DijkstraResult,
}

impl NavigationObservation {
    pub(in crate::scenario) fn route_matches(&self) -> bool {
        self.complete && self.selected.is_some() && self.selected_route == self.expected_route
    }

    pub(in crate::scenario) fn cost_matches(&self) -> bool {
        self.selected
            .as_ref()
            .is_some_and(|selected| (selected.cost - self.expected.cost).abs() <= COST_TOLERANCE)
    }

    pub(in crate::scenario) fn route_actual(&self) -> String {
        format!(
            "public route `{}`, complete={}, independent route `{}`, waypoints={:?}, \
             selected corridor={}, Dijkstra corridor={:?}",
            self.selected_route.as_str(),
            self.complete,
            self.expected_route.as_str(),
            self.waypoints,
            self.selected.as_ref().map_or_else(
                || "unclassified".to_owned(),
                |selected| format!("{:?}", selected.corridor)
            ),
            self.expected.corridor,
        )
    }

    pub(in crate::scenario) fn cost_actual(&self) -> String {
        format!(
            "public-route independent cost {}, Dijkstra minimum {:.9}, public geometric length \
             {:.9}",
            self.selected.as_ref().map_or_else(
                || "unavailable".to_owned(),
                |selected| format!("{:.9}", selected.cost)
            ),
            self.expected.cost,
            self.geometric_length,
        )
    }

    #[cfg(test)]
    pub(in crate::scenario) fn failure_detail(&self) -> String {
        format!("{}; {}", self.route_actual(), self.cost_actual())
    }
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

pub(in crate::scenario) fn observe_public_query(
    mesh: &NavMesh3D,
    query: &mut NavMeshQuery3D,
) -> Result<NavigationObservation, String> {
    query.set_area_cost(BLOCKED_AREA, 0.0);
    query.set_area_cost(DIRECT_AREA, DIRECT_COST);
    query.set_area_cost(DETOUR_AREA, DETOUR_COST);
    query.set_area_cost(TERMINAL_AREA, TERMINAL_COST);

    let (start_polygon, goal_polygon) = independent_endpoints(mesh)?;
    let expected = independent_dijkstra(mesh, start_polygon, goal_polygon, RouteFilter::All)
        .ok_or_else(|| {
            "independent Dijkstra found no route through the reviewed graph".to_owned()
        })?;
    let expected_route = corridor_route(mesh, &expected.corridor);
    let public_path = query.find_path(START, GOAL);
    let waypoints = public_path.waypoints().to_vec();
    let selected_route = waypoint_route(&waypoints);
    let selected = independent_dijkstra(
        mesh,
        start_polygon,
        goal_polygon,
        RouteFilter::Only(selected_route),
    );

    Ok(NavigationObservation {
        complete: public_path.is_complete(),
        waypoints,
        geometric_length: public_path.total_length(),
        selected_route,
        selected,
        expected_route,
        expected,
    })
}

pub(in crate::scenario) fn qualify_reviewed_graph(mesh: &NavMesh3D) -> Result<(), String> {
    for (area, cost) in [
        (DIRECT_AREA, DIRECT_COST),
        (DETOUR_AREA, DETOUR_COST),
        (TERMINAL_AREA, TERMINAL_COST),
    ] {
        if !(0.0..1.0).contains(&cost) || cost == 0.0 {
            return Err(format!(
                "reviewed passable area {area} has non-sub-unit cost {cost}"
            ));
        }
    }
    if reviewed_area_cost(BLOCKED_AREA) != 0.0 {
        return Err("reviewed blocked area has a non-zero traversal cost".to_owned());
    }
    let (start_polygon, goal_polygon) = independent_endpoints(mesh)?;
    let minimum = independent_dijkstra(mesh, start_polygon, goal_polygon, RouteFilter::All)
        .ok_or_else(|| "reviewed graph has no independent minimum route".to_owned())?;
    let direct = independent_dijkstra(
        mesh,
        start_polygon,
        goal_polygon,
        RouteFilter::Only(Route::Direct),
    )
    .ok_or_else(|| "reviewed graph has no direct branch".to_owned())?;
    let detour = independent_dijkstra(
        mesh,
        start_polygon,
        goal_polygon,
        RouteFilter::Only(Route::UpperDetour),
    )
    .ok_or_else(|| "reviewed graph has no upper-detour branch".to_owned())?;
    if corridor_route(mesh, &minimum.corridor) != Route::UpperDetour {
        return Err("independent Dijkstra did not select the reviewed upper detour".to_owned());
    }
    if (minimum.cost - detour.cost).abs() > COST_TOLERANCE || detour.cost >= direct.cost {
        return Err(format!(
            "reviewed branch costs are invalid: minimum={:.9}, detour={:.9}, direct={:.9}",
            minimum.cost, detour.cost, direct.cost
        ));
    }
    Ok(())
}

fn independent_endpoints(mesh: &NavMesh3D) -> Result<(u32, u32), String> {
    Ok((
        independently_containing_polygon(mesh, START)?,
        independently_containing_polygon(mesh, GOAL)?,
    ))
}

fn independently_containing_polygon(mesh: &NavMesh3D, point: Vec3) -> Result<u32, String> {
    let candidates = mesh
        .polygons()
        .iter()
        .enumerate()
        .filter(|(_, polygon)| polygon_contains_xz(mesh, polygon, point))
        .map(|(index, _)| index as u32)
        .collect::<Vec<_>>();
    match candidates.as_slice() {
        [polygon] => Ok(*polygon),
        [] => Err(format!(
            "independent geometry found no polygon containing {point:?}"
        )),
        _ => Err(format!(
            "independent geometry found ambiguous polygons {candidates:?} containing {point:?}"
        )),
    }
}

fn polygon_contains_xz(mesh: &NavMesh3D, polygon: &NavMeshPolygon, point: Vec3) -> bool {
    if polygon.vertex_count != 3 {
        return false;
    }
    let [a, b, c] = [
        mesh.vertices()[polygon.vertex_indices[0] as usize],
        mesh.vertices()[polygon.vertex_indices[1] as usize],
        mesh.vertices()[polygon.vertex_indices[2] as usize],
    ];
    let first = cross_xz(a, b, point);
    let second = cross_xz(b, c, point);
    let third = cross_xz(c, a, point);
    let has_negative = first < 0.0 || second < 0.0 || third < 0.0;
    let has_positive = first > 0.0 || second > 0.0 || third > 0.0;
    !has_negative || !has_positive
}

fn cross_xz(a: Vec3, b: Vec3, point: Vec3) -> f32 {
    (b.x - a.x) * (point.z - a.z) - (b.z - a.z) * (point.x - a.x)
}

fn independent_dijkstra(
    mesh: &NavMesh3D,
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

fn oracle_position(mesh: &NavMesh3D, polygon: u32, start_polygon: u32, goal_polygon: u32) -> Vec3 {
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

fn corridor_route(mesh: &NavMesh3D, corridor: &[u32]) -> Route {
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

pub(in crate::scenario) fn reviewed_two_route_mesh() -> NavMesh3D {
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
    let mut mesh = NavMesh3D::new(0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_reference_selects_the_upper_detour() {
        let mesh = reviewed_two_route_mesh();
        qualify_reviewed_graph(&mesh).unwrap();
        let (start, goal) = independent_endpoints(&mesh).unwrap();
        let minimum = independent_dijkstra(&mesh, start, goal, RouteFilter::All).unwrap();

        assert_eq!(corridor_route(&mesh, &minimum.corridor), Route::UpperDetour);
    }

    #[test]
    fn independent_branch_costs_distinguish_the_reviewed_routes() {
        let mesh = reviewed_two_route_mesh();
        let (start, goal) = independent_endpoints(&mesh).unwrap();
        let direct =
            independent_dijkstra(&mesh, start, goal, RouteFilter::Only(Route::Direct)).unwrap();
        let detour =
            independent_dijkstra(&mesh, start, goal, RouteFilter::Only(Route::UpperDetour))
                .unwrap();

        assert!(detour.cost < direct.cost, "{detour:?} versus {direct:?}");
    }
}
