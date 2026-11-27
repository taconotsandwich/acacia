use acacia_app::{App, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::{Children, GlobalTransform2D, Parent};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation2d::{
    BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshObstacle2D, NavMeshSource,
    NavMeshSurface2D, NavigationConfig2D, NavigationPlugin2D, NavigationWorld2D, ObstacleShape2D,
    SourceOutline,
};
use glam::Vec2;

fn outline() -> Vec<Vec2> {
    vec![
        Vec2::ZERO,
        Vec2::new(8.0, 0.0),
        Vec2::splat(8.0),
        Vec2::new(0.0, 8.0),
    ]
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(NavigationPlugin2D);
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world
        .resource_mut::<NavigationConfig>()
        .agent_types
        .push(AgentType {
            radius: 0.0,
            ..Default::default()
        });
    app
}

#[test]
fn unconfigured_agent_types_use_the_builtin_humanoid_but_explicit_lists_are_authoritative() {
    let mut app = App::new();
    app.add_plugin(NavigationPlugin2D);
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        NavMeshSurface2D {
            outline: outline(),
            ..Default::default()
        },
    );
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(0)
            .unwrap()
            .navmesh()
            .bounds(),
        (Vec2::splat(0.5), Vec2::splat(7.5))
    );
    app.world.resource_mut::<NavigationConfig>().agent_types = vec![AgentType {
        id: 3,
        radius: 0.0,
        ..Default::default()
    }];
    assert_eq!(
        NavigationWorld2D::bake_scene(&mut app.world, 0),
        Err(BakeError2D::UnknownAgentType(0))
    );
    NavigationWorld2D::bake_scene(&mut app.world, 3).unwrap();
    assert_eq!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(3)
            .unwrap()
            .navmesh()
            .bounds(),
        (Vec2::ZERO, Vec2::splat(8.0))
    );
}

#[test]
fn scene_bake_collects_active_transformed_surfaces_and_static_obstacles() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        NavMeshSurface2D {
            outline: outline(),
            ..Default::default()
        },
    );
    app.world.add_component(
        surface,
        GlobalTransform2D {
            position: Vec2::new(10.0, 20.0),
            ..Default::default()
        },
    );
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle2D {
            shape: ObstacleShape2D::Box {
                half_extents: Vec2::ONE,
            },
            carve: false,
            ..Default::default()
        },
    );
    app.world.add_component(
        obstacle,
        GlobalTransform2D {
            position: Vec2::new(14.0, 24.0),
            ..Default::default()
        },
    );
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    let mesh = app
        .world
        .resource::<NavigationWorld2D>()
        .get_query(0)
        .unwrap()
        .navmesh()
        .clone();
    assert_eq!(
        mesh.bounds(),
        (Vec2::new(10.0, 20.0), Vec2::new(18.0, 28.0))
    );
    assert!(mesh.locate(Vec2::new(14.0, 24.0)).is_none());
    app.world
        .set_component_enabled::<NavMeshObstacle2D>(obstacle, false);
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(0)
            .unwrap()
            .navmesh()
            .locate(Vec2::new(14.0, 24.0))
            .is_some()
    );
    app.world
        .set_component_enabled::<NavMeshSurface2D>(surface, false);
    assert_eq!(
        NavigationWorld2D::bake_scene(&mut app.world, 0),
        Err(BakeError2D::NoWalkableArea)
    );
    assert_eq!(
        NavigationWorld2D::bake_scene(&mut app.world, 12),
        Err(BakeError2D::UnknownAgentType(12))
    );
}

#[test]
fn rooted_sources_honor_surface_area_agent_filter_and_collect_children() {
    let mut app = app();
    let root = app.world.spawn();
    app.world.add_component(
        root,
        NavMeshSurface2D {
            agent_type_ids: smallvec::smallvec![3],
            area_override: Some(4),
            ..Default::default()
        },
    );
    let source = app.world.spawn();
    app.world.add_component(
        source,
        NavMeshSource {
            outlines: vec![SourceOutline {
                points: outline(),
                area: 2,
            }],
            obstructions: Vec::new(),
        },
    );
    app.world
        .add_component(source, GlobalTransform2D::identity());
    app.world.set_parent(source, root);
    let outside = app.world.spawn();
    app.world.add_component(
        outside,
        NavMeshSource {
            outlines: vec![SourceOutline {
                points: outline(),
                area: 8,
            }],
            obstructions: Vec::new(),
        },
    );
    let mut builder = NavMeshBuilder2D::new();
    builder.add_sources(&app.world, root);
    let mut agent = app.world.resource::<NavigationConfig>().agent_types[0].clone();
    assert_eq!(
        builder
            .bake(&agent, &NavMeshBakeSettings2D::default())
            .unwrap_err(),
        BakeError2D::NoWalkableArea
    );
    agent.id = 3;
    let mesh = builder
        .bake(&agent, &NavMeshBakeSettings2D::default())
        .unwrap();
    assert!(mesh.polygons().iter().all(|polygon| polygon.area == 4));
    app.world
        .get_component_mut::<NavMeshSurface2D>(root)
        .unwrap()
        .collect_children = false;
    builder.clear();
    builder.add_sources(&app.world, root);
    assert_eq!(
        builder
            .bake(&agent, &NavMeshBakeSettings2D::default())
            .unwrap_err(),
        BakeError2D::NoWalkableArea
    );
}

#[test]
fn navigation2d_settings_roundtrip_and_scene_bake_uses_vertex_cap() {
    let mut table = Table::new();
    table.insert("auto_bake".into(), Value::Boolean(false));
    table.insert("obstacle_layers".into(), Value::Integer(5));
    let mut bake = Table::new();
    bake.insert("max_verts_per_poly".into(), Value::Integer(3));
    table.insert("bake".into(), Value::Table(bake));
    let config = NavigationConfig2D::from_value_table(&table).unwrap();
    assert_eq!(NavigationConfig2D::KEY, "navigation2d");
    assert!(!config.auto_bake);
    assert_eq!(config.obstacle_layers, 5);
    let mut app = app();
    app.world.insert_resource(config);
    let surface = app.world.spawn();
    app.world.add_component(
        surface,
        NavMeshSurface2D {
            outline: outline(),
            ..Default::default()
        },
    );
    NavigationWorld2D::bake_scene(&mut app.world, 0).unwrap();
    assert!(
        app.world
            .resource::<NavigationWorld2D>()
            .get_query(0)
            .unwrap()
            .navmesh()
            .polygons()
            .iter()
            .all(|polygon| polygon.vertex_indices.len() == 3)
    );
}
