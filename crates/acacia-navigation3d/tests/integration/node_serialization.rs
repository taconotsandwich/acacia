//! Round-trip navigation components through the node-file TOML format.
//! Runtime fields (`velocity`, `path`, `waypoint_index`, ...) are not
//! preserved; only the authored configuration fields must match.

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_navigation_core::{ObstacleShape3D, OffMeshLink};
use acacia_navigation3d::{
    NavMeshAgent3D, NavMeshObstacle3D, NavMeshSurface3D, NavigationPlugin3D,
};
use acacia_node::{
    NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string,
};
use glam::Vec3;
use smallvec::SmallVec;
use uuid::Uuid;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(NavigationPlugin3D);
    app
}

/// Spawn a 3D node entity with a stable id, stamping the authoritative
/// `NodeDimension::D3` marker and its matching `LocalTransform3D` so the entity
/// satisfies `save_node`'s marker-driven serialization, mirroring `create_node`.
fn spawn_3d_node(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world
        .add_component(entity, LocalTransform3D::identity());
    entity
}

#[test]
fn nav_mesh_surface_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        NavMeshSurface3D {
            agent_type_ids: SmallVec::from_vec(vec![0u32, 1]),
            area_override: Some(3),
            collect_children: false,
        },
    );

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "NavSurface",
        &[entity],
    )
    .expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let surface = loaded_app
        .world
        .get_component::<NavMeshSurface3D>(loaded_entity)
        .expect("NavMeshSurface3D restored");
    assert_eq!(surface.agent_type_ids.as_slice(), &[0u32, 1]);
    assert_eq!(surface.area_override, Some(3));
    assert!(!surface.collect_children);
}

#[test]
fn nav_mesh_agent_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    let mut agent = NavMeshAgent3D::default();
    agent.agent_type_id = 7;
    agent.speed = 2.25;
    agent.angular_speed = 60.0;
    agent.acceleration = 12.5;
    agent.stopping_distance = 0.75;
    agent.avoidance_enabled = false;
    agent.avoidance_priority = 11;
    agent.auto_braking = false;
    // Mutate runtime fields too: they should NOT round-trip (they are
    // `#[serde(skip)]` on the component) but must not break the save.
    agent.set_destination(Vec3::new(1.0, 0.0, 1.0));
    app.world.add_component(entity, agent);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file =
        save_node(&app.world, &registry, Uuid::new_v4(), "NavAgent", &[entity]).expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let loaded = loaded_app
        .world
        .get_component::<NavMeshAgent3D>(loaded_entity)
        .expect("NavMeshAgent3D restored");
    assert_eq!(loaded.agent_type_id, 7);
    assert!((loaded.speed - 2.25).abs() < 1e-6);
    assert!((loaded.angular_speed - 60.0).abs() < 1e-6);
    assert!((loaded.acceleration - 12.5).abs() < 1e-6);
    assert!((loaded.stopping_distance - 0.75).abs() < 1e-6);
    assert!(!loaded.avoidance_enabled);
    assert_eq!(loaded.avoidance_priority, 11);
    assert!(!loaded.auto_braking);
    // Runtime fields default to clean state.
    assert!(loaded.destination().is_none());
    assert!(loaded.path().is_empty());
    assert_eq!(loaded.velocity(), Vec3::ZERO);
    assert!(!loaded.has_reached_destination());
    assert!(!loaded.is_on_off_mesh_link());
}

#[test]
fn nav_mesh_obstacle_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        NavMeshObstacle3D {
            shape: ObstacleShape3D::Cylinder {
                radius: 1.25,
                height: 2.5,
            },
            carve: false,
            carve_move_threshold: 0.25,
        },
    );

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "NavObstacle",
        &[entity],
    )
    .expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let obstacle = loaded_app
        .world
        .get_component::<NavMeshObstacle3D>(loaded_entity)
        .expect("NavMeshObstacle3D restored");
    assert_eq!(
        obstacle.shape,
        ObstacleShape3D::Cylinder {
            radius: 1.25,
            height: 2.5
        }
    );
    assert!(!obstacle.carve);
    assert!((obstacle.carve_move_threshold - 0.25).abs() < 1e-6);
}

#[test]
fn off_mesh_link_roundtrips_through_toml() {
    let mut app = make_app();

    let entity = spawn_3d_node(&mut app);
    app.world.add_component(
        entity,
        OffMeshLink {
            start: Vec3::new(1.0, 2.0, 3.0),
            end: Vec3::new(4.0, 5.0, 6.0),
            bidirectional: true,
            area: 4,
            width: 1.5,
            tag: "ladder".to_string(),
        },
    );

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "OffMeshLink",
        &[entity],
    )
    .expect("save_node");
    let toml = to_toml_string(&node_file).expect("to_toml_string");

    let mut loaded_app = make_app();
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("load_node");
    let loaded_entity = load.root_entities[0];

    let link = loaded_app
        .world
        .get_component::<OffMeshLink>(loaded_entity)
        .expect("OffMeshLink restored");
    assert_eq!(link.start, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(link.end, Vec3::new(4.0, 5.0, 6.0));
    assert!(link.bidirectional);
    assert_eq!(link.area, 4);
    assert!((link.width - 1.5).abs() < 1e-6);
    assert_eq!(link.tag, "ladder");
}
