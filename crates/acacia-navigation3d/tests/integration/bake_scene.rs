use acacia_app::{App, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::{Children, Parent, WorldTransform3D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::{
    BakeError3D, NavMeshBakeSettings3D, NavMeshBuilder3D, NavMeshObstacle3D, NavMeshSource3D, NavMeshSurface3D,
    NavigationPlugin3D, NavigationSettings3D, NavigationWorld3D, ObstacleShape3D, OffMeshLink, SourceSurface3D, engine,
};
use glam::Vec3;

fn floor_quad(min_x: f32, min_z: f32, max_x: f32, max_z: f32, y: f32) -> (Vec<Vec3>, Vec<u32>) {
    (
        vec![
            Vec3::new(min_x, y, min_z),
            Vec3::new(min_x, y, max_z),
            Vec3::new(max_x, y, max_z),
            Vec3::new(max_x, y, min_z),
        ],
        vec![0, 1, 2, 0, 2, 3],
    )
}

fn floor_source(area: Option<u8>) -> NavMeshSource3D {
    let (vertices, indices) = floor_quad(0.0, 0.0, 8.0, 8.0, 0.0);
    NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices,
            indices,
            area,
        }],
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

#[test]
fn unconfigured_agent_types_use_the_builtin_humanoid_but_explicit_lists_are_authoritative() {
    let mut app = App::new();
    app.add_plugin(NavigationPlugin3D);
    let source = app.world.spawn();
    app.world.add_component(source, floor_source(None));
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    assert!(
        app.world
            .resource::<NavigationWorld3D>()
            .sample_position(Vector3::new(4.0, 0.0, 4.0), 1.0, NavAgentTypeId::new(0))
            .is_some()
    );
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        id: NavAgentTypeId::new(3),
        radius: 0.0,
        ..Default::default()
    }];
    assert!(matches!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)),
        Err(BakeError3D::UnknownAgentType(0))
    ));
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(3)).unwrap();
    assert!(
        app.world
            .resource::<NavigationWorld3D>()
            .sample_position(Vector3::new(4.0, 0.0, 4.0), 1.0, NavAgentTypeId::new(3))
            .is_some()
    );
}

#[test]
fn scene_bake_collects_active_transformed_sources_static_obstacles_and_links() {
    let mut app = app();
    let source = app.world.spawn();
    app.world.add_component(source, floor_source(None));
    app.world.add_component(
        source,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(10.0, 0.0, 20.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::box_shape(Vector3::new(1.5, 2.0, 1.5)))
            .unwrap()
            .with_carve(false),
    );
    app.world.add_component(
        obstacle,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(14.0, 0.5, 24.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    let link_entity = app.world.spawn();
    app.world.add_component(
        link_entity,
        OffMeshLink::default()
            .with_start(Vector3::new(11.0, 0.0, 21.0))
            .unwrap()
            .with_end(Vector3::new(17.0, 0.0, 27.0))
            .unwrap(),
    );
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    {
        let nav_world = app.world.resource::<NavigationWorld3D>();
        let query = engine::query(&nav_world, NavAgentTypeId::new(0)).unwrap();
        assert_eq!(query.nav_mesh().off_mesh_links().len(), 1);
        assert!(
            query
                .find_nearest_poly(Vec3::new(11.0, 0.0, 21.0), Vec3::new(0.2, 1.0, 0.2))
                .is_some()
        );
        assert!(
            query
                .find_nearest_poly(Vec3::new(14.0, 0.0, 24.0), Vec3::new(0.2, 1.0, 0.2))
                .is_none()
        );
    }
    app.world.set_component_enabled::<NavMeshObstacle3D>(obstacle, false);
    engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)).unwrap();
    assert!(
        engine::query(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0))
            .unwrap()
            .find_nearest_poly(Vec3::new(14.0, 0.0, 24.0), Vec3::new(0.2, 1.0, 0.2))
            .is_some()
    );
    app.world.set_active(source, false);
    assert!(matches!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(0)),
        Err(BakeError3D::NoGeometry)
    ));
    assert!(matches!(
        engine::bake_scene(&mut app.world, NavAgentTypeId::new(12)),
        Err(BakeError3D::UnknownAgentType(12))
    ));
}

#[test]
fn rooted_sources_honor_surface_area_agent_filter_and_collect_children() {
    let mut app = app();
    let root = app.world.spawn();
    app.world.add_component(
        root,
        NavMeshSurface3D::default()
            .with_agent_type_ids(vec![NavAgentTypeId::new(3)])
            .with_area_override(Some(NavAreaId::new(4).unwrap())),
    );
    let source = app.world.spawn();
    app.world.add_component(source, floor_source(Some(2)));
    app.world.add_component(source, WorldTransform3D::default());
    app.world.set_parent(source, root);
    let outside = app.world.spawn();
    app.world.add_component(outside, floor_source(Some(8)));
    let mut builder = NavMeshBuilder3D::new();
    engine::builder_add_sources(&mut builder, &app.world, root);
    let mut agent = app.world.resource::<NavigationSettings>().agent_types[0].clone();
    assert!(matches!(
        engine::builder_bake(&builder, &agent, &NavMeshBakeSettings3D::default()),
        Err(BakeError3D::NoGeometry)
    ));
    agent.id = NavAgentTypeId::new(3);
    let mesh = engine::builder_bake(&builder, &agent, &NavMeshBakeSettings3D::default()).unwrap();
    assert!(!mesh.polygons().is_empty());
    assert!(mesh.polygons().iter().all(|polygon| polygon.area == 4));
    app.world
        .get_component_mut::<NavMeshSurface3D>(root)
        .unwrap()
        .set_collect_children(false);
    builder.clear();
    engine::builder_add_sources(&mut builder, &app.world, root);
    assert!(matches!(
        engine::builder_bake(&builder, &agent, &NavMeshBakeSettings3D::default()),
        Err(BakeError3D::NoGeometry)
    ));
}

#[test]
fn navigation3d_settings_roundtrip_auto_bake_and_bake_defaults() {
    assert!(NavigationSettings3D::default().auto_bake);
    let mut table = Table::new();
    table.insert("auto_bake".into(), Value::Boolean(false));
    let mut bake = Table::new();
    bake.insert("cell_size".into(), Value::Float(0.5));
    table.insert("bake".into(), Value::Table(bake));
    let config = NavigationSettings3D::from_value_table(&table).unwrap();
    assert_eq!(NavigationSettings3D::KEY, "navigation3d");
    assert!(!config.auto_bake);
    assert!((config.bake.cell_size - 0.5).abs() < 1e-6);
}
