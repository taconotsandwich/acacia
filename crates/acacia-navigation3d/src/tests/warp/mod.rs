use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use glam::Vec3;

use super::*;
use crate::bvh::NavBvh;
use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use crate::off_mesh_link::OffMeshLink;

/// A world with the square from the origin to (10, 0, 10) for agent type 0 to
/// walk on.
fn world() -> World {
    let vertices = vec![
        Vec3::ZERO,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(0.0, 0.0, 10.0),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices,
        vertex_count: 4,
        area: AREA_WALKABLE,
        ..Default::default()
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE], bvh);
    let mut nav_world = NavigationWorld3D::new();
    nav_world.load_nav_mesh(NavAgentTypeId::new(0), mesh);
    let mut world = World::new();
    world.insert_resource(nav_world);
    world
}

fn moving_agent(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.insert(entity, Transform3D::identity());
    world.insert(entity, WorldTransform3D::default());
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(9.0, 0.0, 9.0)).unwrap();
    agent.state.velocity = Vector3::UNIT_X;
    agent.on_off_mesh_link = true;
    agent.current_off_mesh_link = Some(OffMeshLink::default());
    world.insert(entity, agent);
    entity
}

fn position(world: &World, entity: Entity) -> Vector3 {
    world.get::<Transform3D>(entity).unwrap().local_position()
}

#[test]
fn a_warp_lands_on_the_navmesh_and_stops_the_agent() {
    let mut world = world();
    let entity = moving_agent(&mut world);

    assert_eq!(
        NavMeshAgent3D::warp(&mut world, entity, Vector3::new(5.0, 1.0, 10.5)),
        Ok(true)
    );

    assert_eq!(position(&world, entity), Vector3::new(5.0, 0.0, 10.0));
    let agent = world.get::<NavMeshAgent3D>(entity).unwrap();
    assert_eq!(agent.destination(), None);
    assert_eq!(agent.velocity(), Vector3::ZERO);
    assert!(!agent.is_on_off_mesh_link());
    assert!(agent.current_off_mesh_link().is_none());
}

#[test]
fn a_warp_to_nowhere_changes_nothing() {
    let mut world = world();
    let entity = moving_agent(&mut world);

    assert_eq!(
        NavMeshAgent3D::warp(&mut world, entity, Vector3::new(500.0, 0.0, 0.0)),
        Ok(false)
    );
    world
        .get_mut::<NavMeshAgent3D>(entity)
        .unwrap()
        .set_agent_type_id(NavAgentTypeId::new(4));
    assert_eq!(
        NavMeshAgent3D::warp(&mut world, entity, Vector3::ONE),
        Ok(false),
        "agent type 4 has no navmesh"
    );

    assert_eq!(position(&world, entity), Vector3::ZERO);
    let agent = world.get::<NavMeshAgent3D>(entity).unwrap();
    assert_eq!(agent.destination(), Some(Vector3::new(9.0, 0.0, 9.0)));
    assert!(agent.is_on_off_mesh_link());
}

#[test]
fn a_warp_refuses_a_bad_position_and_a_node_without_an_agent() {
    let mut world = world();
    let entity = moving_agent(&mut world);
    let bare = world.spawn();

    assert_eq!(
        NavMeshAgent3D::warp(&mut world, entity, Vector3::new(f32::NAN, 0.0, 0.0)),
        Err(NavAgentError::NotFinite("position"))
    );
    assert_eq!(
        NavMeshAgent3D::warp(&mut world, bare, Vector3::ONE),
        Err(NavAgentError::MissingAgent)
    );
}
