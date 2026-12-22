use super::*;

#[test]
fn raycast_requires_a_loaded_query_and_delegates_to_it() {
    let start = Vec3::new(1.0, 0.0, 2.0);
    let end = Vec3::new(3.0, 0.0, 4.0);
    let mut world = NavigationWorld3D::new();

    assert_eq!(world.raycast(start, end, NavAgentTypeId(0)), None);

    world.load_nav_mesh(NavAgentTypeId(0), NavMesh3D::new(NavAgentTypeId(0)));
    let result = world
        .raycast(start, end, NavAgentTypeId(0))
        .expect("loaded navmesh has a query");
    assert!(!result.hit);
    assert_eq!(result.position, start);
}
