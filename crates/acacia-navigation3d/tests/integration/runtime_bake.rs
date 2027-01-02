use acacia_core::engine::ToScript;
use acacia_core::{Entity, Quaternion, Vector3};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::{Children, FixedTimestep, Parent, WorldTransform3D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::{
    BakeSurface, NavMeshAreaModifier, NavMeshBakeSettings3D, NavMeshBuilder3D, NavMeshObstacle3D, NavMeshSource3D,
    NavMeshSurface3D, NavigationPlugin3D, NavigationSettings3D, NavigationWorld3D, ObstacleShape3D, SourceSurface3D,
    engine,
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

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
    let (vertices, indices) = floor_quad(0.0, 0.0, 10.0, 10.0, 0.0);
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
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<acacia_ecs::Transform3D>("Transform3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![AgentType {
        radius: 0.0,
        ..Default::default()
    }];
    app
}

fn tick_once(app: &mut App) {
    {
        let mut timestep = app.world.resource_mut::<FixedTimestep>();
        timestep.accumulator = DT;
        timestep.delta_secs = DT;
    }
    app.update();
}

fn settle_auto_bake(app: &mut App) {
    tick_once(app);
    let deadline = Instant::now() + Duration::from_secs(5);
    while engine::auto_bake_is_pending(&app.world) {
        assert!(Instant::now() < deadline, "async 3D auto-bake timed out");
        std::thread::sleep(Duration::from_millis(2));
        tick_once(app);
    }
}

fn spawn_floor(app: &mut App, area: Option<u8>) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, floor_source(area));
    app.world.add_component(entity, WorldTransform3D::default());
    entity
}

fn generation(app: &App) -> u32 {
    app.world
        .resource::<NavigationWorld3D>()
        .nav_mesh_generation(NavAgentTypeId(0))
}

fn contains(app: &App, point: Vec3, id: u32) -> bool {
    engine::query(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId(id))
        .is_some_and(|query| query.find_nearest_poly(point, Vec3::new(0.25, 1.0, 0.25)).is_some())
}

#[test]
fn load_nav_mesh_by_script_during_running_bake_is_not_overwritten() {
    let mut app = app();
    spawn_floor(&mut app, Some(2));
    tick_once(&mut app);
    assert!(
        engine::auto_bake_is_pending(&app.world),
        "voxel bake should run asynchronously on a worker"
    );

    let (vertices, indices) = floor_quad(50.0, 0.0, 60.0, 10.0, 0.0);
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface {
        vertices: vertices.to_script(),
        indices,
        area_override: Some(acacia_navigation::area::NavAreaId(7)),
    });
    let script_mesh = engine::builder_bake(
        &builder,
        &AgentType {
            radius: 0.0,
            ..Default::default()
        },
        &NavMeshBakeSettings3D::default(),
    )
    .unwrap();
    engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld3D>(),
        NavAgentTypeId(0),
        script_mesh,
    );

    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);
    assert!(
        contains(&app, Vec3::new(55.0, 0.0, 5.0), 0),
        "script load_nav_mesh during a running auto-bake must not be overwritten"
    );
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));
}

#[test]
fn auto_bake_loads_in_flight_result_then_bakes_newest_input_when_scene_changes_meanwhile() {
    let mut app = app();
    let source = spawn_floor(&mut app, Some(2));
    tick_once(&mut app);
    assert!(
        engine::auto_bake_is_pending(&app.world),
        "voxel bake should run asynchronously on a worker"
    );

    std::thread::sleep(Duration::from_millis(20));
    app.world.get_component_mut::<NavMeshSource3D>(source).unwrap().surfaces[0].area = Some(5);

    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 2);
    let nav_world = app.world.resource::<NavigationWorld3D>();
    let polygons = engine::query(&nav_world, NavAgentTypeId(0))
        .unwrap()
        .nav_mesh()
        .polygons();
    assert!(!polygons.is_empty());
    assert!(polygons.iter().all(|polygon| polygon.area == 5));
}

#[test]
fn auto_bake_tracks_sources_transforms_surfaces_modifiers_and_removed_agent_types() {
    let mut app = app();
    app.world
        .resource_mut::<NavigationSettings>()
        .agent_types
        .push(AgentType {
            id: NavAgentTypeId(3),
            radius: 2.5,
            ..Default::default()
        });
    let source = spawn_floor(&mut app, Some(2));
    let wall = app.world.spawn();
    app.world.add_component(
        wall,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::Box {
                half_extents: Vector3::new(0.5, 1.0, 6.0),
            })
            .with_carve(false),
    );
    app.world.add_component(
        wall,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.5, 0.5, 5.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    settle_auto_bake(&mut app);
    assert!(contains(&app, Vec3::new(2.5, 0.0, 5.0), 0));
    assert!(!contains(&app, Vec3::new(2.5, 0.0, 5.0), 3));
    assert!(contains(&app, Vec3::new(7.0, 0.0, 5.0), 3));

    {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(source).unwrap();
        *wt = acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(20.0, 0.0, 20.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world();
    }
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 2);
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));
    assert!(contains(&app, Vec3::new(25.0, 0.0, 25.0), 0));

    let modifier = app.world.spawn();
    app.world.add_component(
        modifier,
        NavMeshAreaModifier {
            area: 6,
            shape: acacia_navigation3d::AreaModifierShape::Box {
                half_extents: Vector3::splat(20.0),
            },
        },
    );
    app.world.add_component(
        modifier,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(25.0, 0.0, 25.0))
            .to_world(),
    );
    app.world.resource_mut::<NavigationSettings>().agent_types.pop();
    settle_auto_bake(&mut app);
    {
        let nav_world = app.world.resource::<NavigationWorld3D>();
        assert_eq!(nav_world.loaded_agent_types(), vec![NavAgentTypeId(0)]);
        assert!(
            engine::query(&nav_world, NavAgentTypeId(0))
                .unwrap()
                .nav_mesh()
                .polygons()
                .iter()
                .all(|polygon| polygon.area == 6)
        );
    }

    app.world.despawn(source);
    settle_auto_bake(&mut app);
    assert!(
        app.world
            .resource::<NavigationWorld3D>()
            .loaded_agent_types()
            .is_empty()
    );
}

#[test]
fn disabled_auto_bake_and_invalid_inputs_preserve_the_loaded_mesh() {
    let mut app = app();
    let root = app.world.spawn();
    app.world
        .add_component(root, NavMeshSurface3D::default().with_collect_children(true));
    let source = spawn_floor(&mut app, None);
    app.world.set_parent(source, root);
    app.world.resource_mut::<NavigationSettings3D>().auto_bake = false;
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 0);

    app.world.resource_mut::<NavigationSettings3D>().auto_bake = true;
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);

    app.world.resource_mut::<NavigationSettings3D>().bake.cell_size = 0.0;
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);
    assert!(contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));

    app.world.resource_mut::<NavigationSettings3D>().bake.cell_size = 0.3;
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 2);

    app.world
        .get_component_mut::<NavMeshSurface3D>(root)
        .unwrap()
        .set_collect_children(false);
    settle_auto_bake(&mut app);
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));

    app.world
        .get_component_mut::<NavMeshSurface3D>(root)
        .unwrap()
        .set_collect_children(true);
    settle_auto_bake(&mut app);
    assert!(contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));
}

#[test]
fn empty_scene_does_not_unload_a_manually_loaded_mesh() {
    let mut app = app();
    let (vertices, indices) = floor_quad(0.0, 0.0, 10.0, 10.0, 0.0);
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface {
        vertices: vertices.to_script(),
        indices,
        area_override: None,
    });
    let manual = engine::builder_bake(
        &builder,
        &AgentType {
            radius: 0.0,
            ..Default::default()
        },
        &NavMeshBakeSettings3D::default(),
    )
    .unwrap();
    engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld3D>(),
        NavAgentTypeId(0),
        manual,
    );
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);

    let entity = spawn_floor(&mut app, None);
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 2);

    let reloaded = engine::builder_bake(
        &builder,
        &AgentType {
            radius: 0.0,
            ..Default::default()
        },
        &NavMeshBakeSettings3D::default(),
    )
    .unwrap();
    engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld3D>(),
        NavAgentTypeId(0),
        reloaded,
    );
    app.world.despawn(entity);
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 3);
    assert!(contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));
}

#[test]
fn static_and_carving_obstacles_apply_correctly_across_async_bakes() {
    let mut app = app();
    app.world.resource_mut::<NavigationSettings>().agent_types = vec![
        AgentType {
            id: NavAgentTypeId(0),
            radius: 0.0,
            ..Default::default()
        },
        AgentType {
            id: NavAgentTypeId(1),
            radius: 0.6,
            ..Default::default()
        },
    ];
    spawn_floor(&mut app, None);
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::Box {
                half_extents: Vector3::new(1.0, 2.0, 1.0),
            })
            .with_carve(false),
    );
    app.world.add_component(
        obstacle,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(5.0, 0.5, 5.0))
            .to_world(),
    );
    settle_auto_bake(&mut app);
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));

    {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(obstacle).unwrap();
        *wt = acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(8.0, 0.5, 5.0))
            .to_world();
    }
    settle_auto_bake(&mut app);
    assert!(contains(&app, Vec3::new(5.0, 0.0, 5.0), 0));
    assert!(!contains(&app, Vec3::new(8.0, 0.0, 5.0), 0));

    // Switch obstacle to runtime carving: stationary carving applies to the newly baked meshes.
    app.world
        .get_component_mut::<NavMeshObstacle3D>(obstacle)
        .unwrap()
        .set_carve(true);
    settle_auto_bake(&mut app);
    assert!(!contains(&app, Vec3::new(8.0, 0.0, 5.0), 0));
    assert!(!contains(&app, Vec3::new(8.0, 0.0, 5.0), 1));
}
