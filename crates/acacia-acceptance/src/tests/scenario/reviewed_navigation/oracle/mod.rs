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
    let direct = independent_dijkstra(&mesh, start, goal, RouteFilter::Only(Route::Direct)).unwrap();
    let detour = independent_dijkstra(&mesh, start, goal, RouteFilter::Only(Route::UpperDetour)).unwrap();

    assert!(detour.cost < direct.cost, "{detour:?} versus {direct:?}");
}

#[test]
fn waypoint_route_distinguishes_direct_from_upper_detour_threshold() {
    assert_eq!(
        waypoint_route(&[Vec3::new(0.2, 0.0, 2.2), Vec3::new(8.8, 0.0, 2.8)]),
        Route::Direct
    );
    assert_eq!(waypoint_route(&[Vec3::new(4.0, 0.0, 3.0)]), Route::UpperDetour);
}
