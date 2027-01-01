use super::*;
use acacia_core::engine::ToGlam;

fn square(min: Vec2) -> (Vec<Vec2>, u8) {
    (vec![min, min + Vec2::X, min + Vec2::ONE, min + Vec2::Y], 0)
}

fn with_area((points, _): (Vec<Vec2>, u8), area: u8) -> (Vec<Vec2>, u8) {
    (points, area)
}

fn query(polygons: &[(Vec<Vec2>, u8)]) -> NavMeshQuery2D {
    NavMeshQuery2D::new(Arc::new(
        NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), polygons).expect("the test mesh is valid"),
    ))
}

/// Squares A at `[0, 1]²` and B at `[1, 2] x [0, 1]`, B with area 3.
fn two_squares() -> NavMeshQuery2D {
    query(&[square(Vec2::ZERO), with_area(square(Vec2::X), 3)])
}

/// A bottom row S, M, G with M of area 3, under a top row of area 4.
fn two_rows() -> NavMeshQuery2D {
    query(&[
        square(Vec2::ZERO),
        with_area(square(Vec2::X), 3),
        square(Vec2::new(2.0, 0.0)),
        with_area(square(Vec2::Y), 4),
        with_area(square(Vec2::ONE), 4),
        with_area(square(Vec2::new(2.0, 1.0)), 4),
    ])
}

fn assert_waypoints(path: &NavPath2D, expected: &[Vec2]) {
    assert_eq!(path.waypoints().len(), expected.len(), "{path:?}");
    for (waypoint, expected) in path.waypoints().iter().zip(expected) {
        assert!(waypoint.to_glam().abs_diff_eq(*expected, 1e-5), "{path:?}");
    }
}

#[test]
fn paths_bend_around_the_corner_of_an_l() {
    let query = query(&[square(Vec2::ZERO), square(Vec2::X), square(Vec2::ONE)]);

    let path = query.find_path(Vec2::new(0.5, 0.9), Vec2::new(1.1, 1.9));

    assert_waypoints(&path, &[Vec2::new(0.5, 0.9), Vec2::ONE, Vec2::new(1.1, 1.9)]);
    assert!(path.is_complete());
    let length = Vec2::new(0.5, 0.9).distance(Vec2::ONE) + Vec2::ONE.distance(Vec2::new(1.1, 1.9));
    assert!((path.total_length() - length).abs() < 1e-5);
}

#[test]
fn paths_start_and_end_on_the_nav_mesh() {
    let query = two_squares();

    assert_waypoints(
        &query.find_path(Vec2::new(-1.0, 0.5), Vec2::new(1.5, 0.5)),
        &[Vec2::new(0.0, 0.5), Vec2::new(1.5, 0.5)],
    );
    assert_waypoints(
        &query.find_path(Vec2::new(0.5, 0.5), Vec2::new(0.5, 0.5)),
        &[Vec2::new(0.5, 0.5)],
    );
    assert!(query.find_path(Vec2::new(-3.0, 0.5), Vec2::new(1.5, 0.5)).is_empty());
    assert!(query.find_path(Vec2::new(0.5, 0.5), Vec2::new(1.5, 5.0)).is_empty());
}

#[test]
fn area_costs_steer_paths_and_impassable_areas_block_them() {
    let mut query = two_rows();
    let (start, goal) = (Vec2::new(0.5, 0.5), Vec2::new(2.5, 0.5));

    assert_waypoints(&query.find_path(start, goal), &[start, goal]);

    query.set_area_cost(3, 10.0);
    assert_eq!(query.area_cost(3), 10.0);
    assert_waypoints(
        &query.find_path(start, goal),
        &[start, Vec2::ONE, Vec2::new(2.0, 1.0), goal],
    );
    assert!(query.is_reachable(start, goal));

    query.set_area_cost(3, 0.0);
    assert!(query.is_reachable(start, goal));
    assert_eq!(query.find_path(start, goal).waypoints().len(), 4);

    query.set_area_cost(4, 0.0);
    assert!(query.find_path(start, goal).is_empty());
    assert!(!query.is_reachable(start, goal));
    // An impassable goal polygon is unreachable even from next door.
    assert!(!query.is_reachable(start, Vec2::new(1.5, 0.5)));
}

#[test]
fn area_costs_out_of_range_read_as_impassable() {
    let mut query = two_squares();

    assert_eq!(query.area_cost(0), 1.0);
    assert_eq!(query.area_cost(1), 0.0);
    assert_eq!(query.area_cost(2), 2.0);
    query.set_area_cost(MAX_AREAS as u8, 5.0);
    assert_eq!(query.area_cost(MAX_AREAS as u8), 0.0);
}

#[test]
fn separate_islands_are_unreachable() {
    let query = query(&[square(Vec2::ZERO), square(Vec2::new(3.0, 0.0))]);
    let (start, goal) = (Vec2::new(0.5, 0.5), Vec2::new(3.5, 0.5));

    assert!(query.find_path(start, goal).is_empty());
    assert!(!query.is_reachable(start, goal));
    assert!(query.is_reachable(start, Vec2::new(0.9, 0.1)));
}

#[test]
fn samples_the_closest_point_with_its_polygon() {
    let query = two_squares();

    assert_eq!(
        query.sample_position(Vec2::new(0.5, 0.5), 1.0),
        Some(NavMeshHit2D {
            position: Vector2::new(0.5, 0.5),
            normal: Vector2::ZERO,
            distance: 0.0,
            polygon_index: 0,
            area: NavAreaId::WALKABLE,
        })
    );
    assert_eq!(
        query.sample_position(Vec2::new(1.5, 1.5), 1.0),
        Some(NavMeshHit2D {
            position: Vector2::new(1.5, 1.0),
            normal: Vector2::UNIT_Y,
            distance: 0.5,
            polygon_index: 1,
            area: NavAreaId::new(3).unwrap(),
        })
    );
    assert_eq!(query.sample_position(Vec2::new(0.5, -2.0), 1.0), None);
}

#[test]
fn raycasts_stop_at_the_first_wall() {
    let query = two_squares();
    let start = Vec2::new(0.5, 0.5);

    assert_eq!(
        query.raycast(start, Vec2::new(1.5, 0.5)),
        None,
        "the whole ray is walkable"
    );
    assert_eq!(
        query.raycast(start, Vec2::new(0.5, 3.0)),
        Some(NavRaycastHit2D {
            point: Vector2::new(0.5, 1.0),
            normal: Vector2::UNIT_Y,
            distance: 0.5,
            reason: NavRaycastReason::Edge,
        })
    );
    assert_eq!(
        query.raycast(start, Vec2::new(3.0, 0.5)),
        Some(NavRaycastHit2D {
            point: Vector2::new(2.0, 0.5),
            normal: Vector2::UNIT_X,
            distance: 1.5,
            reason: NavRaycastReason::Edge,
        })
    );
    assert_eq!(
        query.raycast(Vec2::new(-5.0, 0.5), start),
        Some(NavRaycastHit2D {
            point: Vector2::new(-5.0, 0.5),
            normal: Vector2::ZERO,
            distance: 0.0,
            reason: NavRaycastReason::StartOffMesh,
        })
    );
}

#[test]
fn raycasts_ignore_area_costs() {
    let mut query = two_squares();
    query.set_area_cost(3, 0.0);

    assert_eq!(query.raycast(Vec2::new(0.5, 0.5), Vec2::new(1.5, 0.5)), None);
}

#[test]
fn the_nearest_walkable_point_skips_blocked_areas() {
    let mut query = two_squares();
    let on_second = Vec2::new(1.25, 0.5);
    assert_eq!(query.nearest_walkable(on_second), Some(on_second));

    query.set_area_cost(3, 0.0);
    assert_eq!(query.nearest_walkable(on_second), Some(Vec2::new(1.0, 0.5)));
    assert_eq!(query.nearest_walkable(Vec2::new(50.0, 0.5)), None);
}
