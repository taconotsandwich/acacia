use acacia_navigation::agent_type::NavAgentTypeId;
use glam::Vec2;

use super::*;
use crate::NavMesh2D;

/// A world with the square `[0, 10]²` for agent type 0 to walk on.
fn world() -> World {
    let square = vec![
        Vec2::ZERO,
        Vec2::new(10.0, 0.0),
        Vec2::splat(10.0),
        Vec2::new(0.0, 10.0),
    ];
    let mesh = NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), &[(square, 0)]).expect("the mesh is valid");
    let mut nav_world = NavigationWorld2D::new();
    nav_world.load_nav_mesh(NavAgentTypeId::new(0), mesh);
    let mut world = World::new();
    world.insert_resource(nav_world);
    world
}

fn moving_agent(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.insert(entity, Transform2D::identity());
    world.insert(entity, WorldTransform2D::default());
    let mut agent = NavMeshAgent2D::default();
    agent.set_destination(Vector2::new(9.0, 9.0)).unwrap();
    agent.state.velocity = Vector2::UNIT_X;
    world.insert(entity, agent);
    entity
}

fn position(world: &World, entity: Entity) -> Vector2 {
    world.get::<Transform2D>(entity).unwrap().local_position()
}

#[test]
fn a_warp_lands_on_the_navmesh_and_stops_the_agent() {
    let mut world = world();
    let entity = moving_agent(&mut world);

    assert_eq!(
        NavMeshAgent2D::warp(&mut world, entity, Vector2::new(5.0, 10.5)),
        Ok(true)
    );

    assert_eq!(position(&world, entity), Vector2::new(5.0, 10.0));
    let agent = world.get::<NavMeshAgent2D>(entity).unwrap();
    assert_eq!(agent.destination(), None);
    assert_eq!(agent.velocity(), Vector2::ZERO);
}

#[test]
fn a_warp_to_nowhere_changes_nothing() {
    let mut world = world();
    let entity = moving_agent(&mut world);

    assert_eq!(
        NavMeshAgent2D::warp(&mut world, entity, Vector2::new(500.0, 0.0)),
        Ok(false)
    );
    world
        .get_mut::<NavMeshAgent2D>(entity)
        .unwrap()
        .set_agent_type_id(NavAgentTypeId::new(4));
    assert_eq!(
        NavMeshAgent2D::warp(&mut world, entity, Vector2::ONE),
        Ok(false),
        "agent type 4 has no navmesh"
    );

    assert_eq!(position(&world, entity), Vector2::ZERO);
    let agent = world.get::<NavMeshAgent2D>(entity).unwrap();
    assert_eq!(agent.destination(), Some(Vector2::new(9.0, 9.0)));
}

#[test]
fn a_warp_refuses_a_bad_position_and_a_node_without_an_agent() {
    let mut world = world();
    let entity = moving_agent(&mut world);
    let bare = world.spawn();

    assert_eq!(
        NavMeshAgent2D::warp(&mut world, entity, Vector2::new(f32::NAN, 0.0)),
        Err(NavAgentError::NotFinite("position"))
    );
    assert_eq!(
        NavMeshAgent2D::warp(&mut world, bare, Vector2::ONE),
        Err(NavAgentError::MissingAgent)
    );
}
