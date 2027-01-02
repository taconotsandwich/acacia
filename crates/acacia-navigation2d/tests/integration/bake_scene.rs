use acacia_app::{App, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use acacia_ecs::{Children, Parent, WorldTransform2D};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation2d::{
    BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshObstacle2D, NavMeshSource2D, NavMeshSurface2D,
    NavigationPlugin2D, NavigationSettings2D, NavigationWorld2D, ObstacleShape2D, SourceOutline, engine,
};
use glam::Vec2;

fn outline() -> Vec<Vec2> {
    vec![Vec2::ZERO, Vec2::new(8.0, 0.0), Vec2::splat(8.0), Vec2::new(0.0, 8.0)]
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(NavigationPlugin2D);
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world
        .resource_mut::<NavigationSettings>()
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
    app.world
        .add_component(surface, NavMeshSurface2D::default().with_outline(outline().to_script()));
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    assert_eq!(
        engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
            .bounds(),
        (Vec2::splat(0.5), Vec2::splat(7.5))
    );
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        id: NavAgentTypeId::new(3),
        radius: 0.0,
        ..Default::default()
    }];
    assert_eq!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)),
        Err(BakeError2D::UnknownAgentType(0))
    );
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(3)).unwrap();
    assert_eq!(
        engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(3))
            .unwrap()
            .nav_mesh()
            .bounds(),
        (Vec2::ZERO, Vec2::splat(8.0))
    );
}

#[test]
fn scene_bake_collects_active_transformed_surfaces_and_static_obstacles() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface2D::default().with_outline(outline().to_script()));
    app.world.add_component(
        surface,
        acacia_ecs::engine::world_transform_2d(Vec2::new(10.0, 20.0), 0.0, glam::Vec2::ONE),
    );
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle2D::default()
            .with_shape(ObstacleShape2D::box_shape(Vector2::ONE))
            .unwrap()
            .with_carve(false),
    );
    app.world.add_component(
        obstacle,
        acacia_ecs::engine::world_transform_2d(Vec2::new(14.0, 24.0), 0.0, glam::Vec2::ONE),
    );
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    let mesh = engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .clone();
    assert_eq!(mesh.bounds(), (Vec2::new(10.0, 20.0), Vec2::new(18.0, 28.0)));
    assert!(mesh.locate(Vec2::new(14.0, 24.0)).is_none());
    app.world.set_component_enabled::<NavMeshObstacle2D>(obstacle, false);
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    assert!(
        engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
            .locate(Vec2::new(14.0, 24.0))
            .is_some()
    );
    app.world.set_component_enabled::<NavMeshSurface2D>(surface, false);
    assert_eq!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)),
        Err(BakeError2D::NoWalkableArea)
    );
    assert_eq!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(12)),
        Err(BakeError2D::UnknownAgentType(12))
    );
}

#[test]
fn rooted_sources_honor_surface_area_agent_filter_and_collect_children() {
    let mut app = app();
    let root = app.world.spawn();
    app.world.add_component(
        root,
        NavMeshSurface2D::default()
            .with_agent_type_ids(vec![NavAgentTypeId::new(3)])
            .with_area_override(Some(NavAreaId::new(4).unwrap())),
    );
    let source = app.world.spawn();
    app.world.add_component(
        source,
        NavMeshSource2D {
            outlines: vec![SourceOutline {
                points: outline(),
                area: NavAreaId::new(2).unwrap(),
            }],
            obstructions: Vec::new(),
        },
    );
    app.world.add_component(source, WorldTransform2D::identity());
    app.world.set_parent(source, root);
    let outside = app.world.spawn();
    app.world.add_component(
        outside,
        NavMeshSource2D {
            outlines: vec![SourceOutline {
                points: outline(),
                area: NavAreaId::new(8).unwrap(),
            }],
            obstructions: Vec::new(),
        },
    );
    let mut builder = NavMeshBuilder2D::new();
    engine::builder_add_sources(&mut builder, &app.world, root);
    let mut agent = app.world.resource::<NavigationSettings>().agent_types[0].clone();
    assert_eq!(
        engine::builder_bake(&builder, &agent, &NavMeshBakeSettings2D::default()).unwrap_err(),
        BakeError2D::NoWalkableArea
    );
    agent.id = NavAgentTypeId::new(3);
    let mesh = engine::builder_bake(&builder, &agent, &NavMeshBakeSettings2D::default()).unwrap();
    assert!(mesh.polygons().iter().all(|polygon| polygon.area == 4));
    app.world
        .get_component_mut::<NavMeshSurface2D>(root)
        .unwrap()
        .set_collect_children(false);
    builder.clear();
    engine::builder_add_sources(&mut builder, &app.world, root);
    assert_eq!(
        engine::builder_bake(&builder, &agent, &NavMeshBakeSettings2D::default()).unwrap_err(),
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
    let config = NavigationSettings2D::from_value_table(&table).unwrap();
    assert_eq!(NavigationSettings2D::KEY, "navigation2d");
    assert!(!config.auto_bake);
    assert_eq!(config.obstacle_layers, acacia_ecs::PhysicsLayerMask(5));
    let mut app = app();
    app.world.insert_resource(config);
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface2D::default().with_outline(outline().to_script()));
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    assert!(
        engine::query(&app.world.resource::<NavigationWorld2D>(), NavAgentTypeId::new(0))
            .unwrap()
            .nav_mesh()
            .polygons()
            .iter()
            .all(|polygon| polygon.vertex_indices.len() == 3)
    );
}
