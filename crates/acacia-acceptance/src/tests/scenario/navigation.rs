use std::sync::Arc;

use acacia_navigation_core::NavMeshQuery3D;

use crate::scenario::reviewed_navigation::oracle::{
    observe_public_query, qualify_reviewed_graph, reviewed_two_route_mesh,
};

#[test]
fn public_navigation_query_matches_independent_dijkstra_with_sub_unit_area_costs() {
    let mesh = Arc::new(reviewed_two_route_mesh());
    qualify_reviewed_graph(&mesh).unwrap();
    let mut query = NavMeshQuery3D::new(Arc::clone(&mesh));
    let observation = observe_public_query(&mesh, &mut query).unwrap();

    assert!(
        observation.route_matches() && observation.cost_matches(),
        "{}",
        observation.failure_detail()
    );
}
