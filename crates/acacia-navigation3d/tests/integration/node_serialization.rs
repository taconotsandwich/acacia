//! Round-trip navigation components through the node-file TOML format.
//! Runtime fields (`velocity`, `path`, `waypoint_index`, ...) are not
//! preserved; only the authored configuration fields must match.

use acacia_app::App;
use acacia_core::{Entity, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation3d::{NavMeshAgent3D, NavMeshObstacle3D, NavMeshSurface3D, NavigationPlugin3D};
use acacia_navigation3d::{ObstacleShape3D, OffMeshLink};
use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
use uuid::Uuid;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(NavigationPlugin3D);
    app
}

/// Spawn a 3D node entity with a stable id, stamping the authoritative
/// `NodeDimension::D3` marker and its matching `Transform3D` so the entity
/// satisfies `save_node`'s marker-driven serialization, mirroring `create_node`.
fn spawn_3d_node(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world.add_component(entity, Transform3D::identity());
    entity
}

#[test]
fn nav_mesh_surface_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        NavMeshSurface3D::default()
            .with_agent_type_ids(vec![NavAgentTypeId::new(0u32), NavAgentTypeId::new(1)])
            .with_area_override(Some(NavAreaId::new(3).unwrap()))
            .with_collect_children(false),
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "NavSurface", &[entity]).expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let surface = loaded_app
        .world
        .get_component::<NavMeshSurface3D>(loaded_entity)
        .expect("NavMeshSurface3D restored");
    assert_eq!(
        surface.agent_type_ids(),
        &[NavAgentTypeId::new(0), NavAgentTypeId::new(1)]
    );
    assert_eq!(surface.area_override(), Some(NavAreaId::new(3).unwrap()));
    assert!(!surface.collect_children());
}

#[test]
fn nav_mesh_agent_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    let mut agent = NavMeshAgent3D::default();
    agent.set_agent_type_id(NavAgentTypeId::new(7));
    agent.set_speed(2.25).unwrap();
    agent.set_angular_speed(60.0).unwrap();
    agent.set_acceleration(12.5).unwrap();
    agent.set_stopping_distance(0.75).unwrap();
    agent.set_avoidance_enabled(false);
    agent.set_avoidance_priority(11).unwrap();
    agent.set_auto_braking(false);
    // Mutate runtime fields too: they should NOT round-trip (they are
    // `#[serde(skip)]` on the component) but must not break the save.
    agent.set_destination(Vector3::new(1.0, 0.0, 1.0)).unwrap();
    app.world.add_component(entity, agent);

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "NavAgent", &[entity]).expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let loaded = loaded_app
        .world
        .get_component::<NavMeshAgent3D>(loaded_entity)
        .expect("NavMeshAgent3D restored");
    assert_eq!(loaded.agent_type_id(), NavAgentTypeId::new(7));
    assert!((loaded.speed() - 2.25).abs() < 1e-6);
    assert!((loaded.angular_speed() - 60.0).abs() < 1e-6);
    assert!((loaded.acceleration() - 12.5).abs() < 1e-6);
    assert!((loaded.stopping_distance() - 0.75).abs() < 1e-6);
    assert!(!loaded.avoidance_enabled());
    assert_eq!(loaded.avoidance_priority(), 11);
    assert!(!loaded.auto_braking());
    // Runtime fields default to clean state.
    assert!(loaded.destination().is_none());
    assert!(loaded.path().is_empty());
    assert_eq!(loaded.velocity(), Vector3::ZERO);
    assert!(!loaded.has_reached_destination());
    assert!(!loaded.is_on_off_mesh_link());
}

#[test]
fn nav_mesh_obstacle_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::cylinder(1.25, 2.5))
            .unwrap()
            .with_carve(false)
            .with_carve_move_threshold(0.25)
            .unwrap(),
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "NavObstacle", &[entity]).expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let obstacle = loaded_app
        .world
        .get_component::<NavMeshObstacle3D>(loaded_entity)
        .expect("NavMeshObstacle3D restored");
    assert_eq!(*obstacle.shape(), ObstacleShape3D::cylinder(1.25, 2.5));
    assert!(!obstacle.carve());
    assert!((obstacle.carve_move_threshold() - 0.25).abs() < 1e-6);
}

#[test]
fn off_mesh_link_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        OffMeshLink::default()
            .with_start(Vector3::new(1.0, 2.0, 3.0))
            .unwrap()
            .with_end(Vector3::new(4.0, 5.0, 6.0))
            .unwrap()
            .with_bidirectional(true)
            .with_area(NavAreaId::new(4).unwrap())
            .with_width(1.5)
            .unwrap()
            .with_tag("ladder".to_string()),
    );

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file = save_node(&app.world, &registry, Uuid::new_v4(), "OffMeshLink", &[entity]).expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let link = loaded_app
        .world
        .get_component::<OffMeshLink>(loaded_entity)
        .expect("OffMeshLink restored");
    assert_eq!(link.start(), Vector3::new(1.0, 2.0, 3.0));
    assert_eq!(link.end(), Vector3::new(4.0, 5.0, 6.0));
    assert!(link.bidirectional());
    assert_eq!(link.area(), NavAreaId::new(4).unwrap());
    assert!((link.width() - 1.5).abs() < 1e-6);
    assert_eq!(link.tag(), "ladder");
}
