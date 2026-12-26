use std::time::{Duration, Instant};

use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{Children, FixedTimestep, Parent, Transform3D, World, WorldTransform3D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;
use glam::{Quat, Vec3};

use super::{AutoBakeState3D, auto_bake_is_pending};
use crate::{NavMeshAgent3D, NavMeshSource3D, NavigationPlugin3D, NavigationWorld3D, SourceSurface3D, engine};

const DT: f32 = 1.0 / 60.0;

fn floor_source(area: Option<u8>) -> NavMeshSource3D {
    NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 10.0),
                Vec3::new(10.0, 0.0, 10.0),
                Vec3::new(10.0, 0.0, 0.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            area,
        }],
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<Transform3D>("Transform3D");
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
    while auto_bake_is_pending(&app.world) {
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

fn scene_builds(world: &World) -> u64 {
    world
        .get_resource::<AutoBakeState3D>()
        .map_or(0, |state| state.scene_builds)
}

fn contains(app: &App, point: Vec3) -> bool {
    engine::query(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId(0))
        .is_some_and(|query| query.find_nearest_poly(point, Vec3::new(0.25, 1.0, 0.25)).is_some())
}

#[test]
fn auto_bake_runs_async_and_still_scenes_do_zero_scene_rebuilds_even_with_moving_agents() {
    let mut app = app();
    spawn_floor(&mut app, None);
    let agent = app.world.spawn();
    let mut component = NavMeshAgent3D::default();
    component.set_destination(Vec3::new(8.0, 0.0, 8.0));
    app.world.add_component(agent, component);
    app.world.add_component(
        agent,
        Transform3D::identity()
            .with_local_position(Vec3::new(1.0, 0.0, 1.0))
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::ONE)
            .to_world(),
    );
    app.world.add_component(
        agent,
        Transform3D::identity().with_local_position(Vec3::new(1.0, 0.0, 1.0)),
    );

    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);
    assert_eq!(scene_builds(&app.world), 1);

    for _ in 0..40 {
        tick_once(&mut app);
    }
    assert_eq!(generation(&app), 1);
    assert_eq!(scene_builds(&app.world), 1);
    assert!(
        !app.world
            .get_component::<NavMeshAgent3D>(agent)
            .unwrap()
            .path()
            .is_empty()
    );
}

#[test]
fn moving_source_gets_a_mesh_while_moving_keeps_one_batch_in_flight_and_ends_at_last_input() {
    fn assert_at_most_one_open_bake(app: &App) {
        let builds = scene_builds(&app.world);
        let loaded_gen = u64::from(generation(app));
        assert!(
            builds <= loaded_gen + 1,
            "no bake may start while one is still open (scene_builds={builds}, generation={loaded_gen})"
        );
    }

    fn move_source_and_tick(app: &mut App, source: Entity, x: f32) {
        {
            let mut wt = app.world.get_component_mut::<WorldTransform3D>(source).unwrap();
            *wt = Transform3D::identity()
                .with_local_position(Vec3::new(x, 0.0, 0.0))
                .with_local_rotation(Quat::IDENTITY)
                .with_local_scale(Vec3::ONE)
                .to_world();
        }
        tick_once(app);
        assert_at_most_one_open_bake(app);
    }

    let mut app = app();
    let source = spawn_floor(&mut app, None);
    tick_once(&mut app);
    assert!(auto_bake_is_pending(&app.world));
    assert_at_most_one_open_bake(&app);

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut step = 0u32;
    let mut last_x;
    loop {
        step += 1;
        last_x = step as f32 * 2.0;
        move_source_and_tick(&mut app, source, last_x);
        if generation(&app) >= 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a source moving every tick must receive a loaded navmesh while it still moves"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    for _ in 0..6 {
        step += 1;
        last_x = step as f32 * 2.0;
        move_source_and_tick(&mut app, source, last_x);
    }

    settle_auto_bake(&mut app);
    assert_at_most_one_open_bake(&app);
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0)));
    assert!(contains(&app, Vec3::new(last_x + 5.0, 0.0, 5.0)));
}
