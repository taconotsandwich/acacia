use acacia_core::{Entity, Quaternion, Vector3};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_ecs::{Children, FixedTimestep, Parent, Transform3D, World, WorldTransform3D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use acacia_navigation::settings::NavigationSettings;
use glam::Vec3;

use super::{AutoBakeState3D, auto_bake_is_pending};
use crate::{
    AreaModifierShape, NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSource3D, NavigationPlugin3D,
    NavigationWorld3D, ObstacleShape3D, SourceSurface3D, engine,
};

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
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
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
        .nav_mesh_generation(NavAgentTypeId::new(0))
}

fn scene_builds(world: &World) -> u64 {
    world
        .get_resource::<AutoBakeState3D>()
        .map_or(0, |state| state.scene_builds)
}

fn evaluated_entities(world: &World) -> u64 {
    world
        .get_resource::<AutoBakeState3D>()
        .map_or(0, |state| state.evaluated_entities)
}

fn contains(app: &App, point: Vec3) -> bool {
    engine::query(&app.world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0))
        .is_some_and(|query| query.find_nearest_poly(point, Vec3::new(0.25, 1.0, 0.25)).is_some())
}

#[test]
fn auto_bake_runs_async_and_still_scenes_do_zero_scene_rebuilds_even_with_moving_agents() {
    let mut app = app();
    spawn_floor(&mut app, None);
    let agent = app.world.spawn();
    let mut component = NavMeshAgent3D::default();
    component.set_destination(Vector3::new(8.0, 0.0, 8.0)).unwrap();
    app.world.add_component(agent, component);
    app.world.add_component(
        agent,
        Transform3D::identity()
            .with_local_position(Vector3::new(1.0, 0.0, 1.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    app.world.add_component(
        agent,
        Transform3D::identity().with_local_position(Vector3::new(1.0, 0.0, 1.0)),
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

    // Once the agent has reached its destination and the scene is completely still,
    // auto_bake_system_3d must evaluate 0 entities per tick.
    app.world.despawn(agent);
    settle_auto_bake(&mut app);
    let before_still = evaluated_entities(&app.world);
    for _ in 0..10 {
        tick_once(&mut app);
    }
    assert_eq!(
        evaluated_entities(&app.world),
        before_still,
        "still scene must evaluate 0 entities in auto_bake_system_3d"
    );
}

#[test]
fn moving_source_waits_for_30_still_ticks_keeps_one_batch_in_flight_and_bakes_other_changes_at_once() {
    fn assert_at_most_one_open_bake(app: &App) {
        let builds = scene_builds(&app.world);
        let loaded_gen = u64::from(generation(app));
        assert!(
            builds <= loaded_gen + 1,
            "no bake may start while one is still open (scene_builds={builds}, generation={loaded_gen})"
        );
    }

    fn set_world_x(app: &mut App, entity: Entity, x: f32) {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
        *wt = Transform3D::identity()
            .with_local_position(Vector3::new(x, 0.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world();
    }

    let mut app = app();
    let mover = spawn_floor(&mut app, None);
    tick_once(&mut app);
    assert!(auto_bake_is_pending(&app.world));
    assert_at_most_one_open_bake(&app);
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 1);
    assert_eq!(scene_builds(&app.world), 1);

    // 1. Move continuously for 300 fixed ticks: zero new bakes while moving.
    let mut last_x = 0.0;
    for step in 1..=300 {
        last_x = step as f32 * 0.5;
        set_world_x(&mut app, mover, last_x);
        tick_once(&mut app);
        assert_at_most_one_open_bake(&app);
        assert_eq!(
            scene_builds(&app.world),
            1,
            "moving source must not start a bake during 300 ticks of continuous movement (tick {step})"
        );
    }

    // 2. Stop moving: 29 still ticks still do not start a bake; tick 30 starts exactly one.
    for quiet in 1..30 {
        tick_once(&mut app);
        assert_eq!(
            scene_builds(&app.world),
            1,
            "stopped source must wait 30 fixed ticks before baking (quiet tick {quiet})"
        );
    }
    tick_once(&mut app);
    assert_eq!(
        scene_builds(&app.world),
        2,
        "stopped source must start exactly one bake on the 30th quiet fixed tick"
    );
    settle_auto_bake(&mut app);
    assert_eq!(generation(&app), 2);
    assert_eq!(scene_builds(&app.world), 2);
    assert!(!contains(&app, Vec3::new(5.0, 0.0, 5.0)));
    assert!(contains(&app, Vec3::new(last_x + 5.0, 0.0, 5.0)));

    // 3. Move continuously across another 300 ticks, and add a second floor on tick 150:
    //    the second floor bakes AT ONCE without waiting for the moving source to rest.
    for step in 1..=300 {
        last_x = 200.0 + step as f32 * 0.5;
        set_world_x(&mut app, mover, last_x);
        if step == 150 {
            let second = app.world.spawn();
            app.world.add_component(second, floor_source(None));
            app.world.add_component(
                second,
                Transform3D::identity()
                    .with_local_position(Vector3::new(0.0, 0.0, 40.0))
                    .to_world(),
            );
        }
        if step > 150 && generation(&app) < 3 {
            std::thread::sleep(Duration::from_millis(2));
        }
        tick_once(&mut app);
        assert_at_most_one_open_bake(&app);
        if step < 150 {
            assert_eq!(scene_builds(&app.world), 2);
        } else if step == 150 {
            assert_eq!(
                scene_builds(&app.world),
                3,
                "adding another source while one moves must start a bake at once"
            );
        } else {
            assert_eq!(
                scene_builds(&app.world),
                3,
                "continuing movement after immediate bake must cause no extra bakes (step {step})"
            );
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while generation(&app) < 3 {
        assert!(Instant::now() < deadline, "immediate bake of second source timed out");
        last_x += 0.5;
        set_world_x(&mut app, mover, last_x);
        std::thread::sleep(Duration::from_millis(2));
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), 3);
    }
    assert!(contains(&app, Vec3::new(5.0, 0.0, 45.0)));
    for _ in 1..30 {
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), 3);
    }
    tick_once(&mut app);
    assert_eq!(scene_builds(&app.world), 4);
    settle_auto_bake(&mut app);
    assert!(contains(&app, Vec3::new(5.0, 0.0, 45.0)));
    assert!(contains(&app, Vec3::new(last_x + 5.0, 0.0, 5.0)));

    // 4. Static obstacle (carve = false) and area modifier follow the same 30-tick rest rule.
    let obstacle = app.world.spawn();
    app.world.add_component(
        obstacle,
        NavMeshObstacle3D::default()
            .with_shape(ObstacleShape3D::Box {
                half_extents: Vector3::splat(1.0),
            })
            .unwrap()
            .with_carve(false),
    );
    app.world.add_component(obstacle, WorldTransform3D::default());
    let modifier = app.world.spawn();
    app.world.add_component(
        modifier,
        NavMeshAreaModifier {
            area: NavAreaId::new(4).unwrap(),
            shape: AreaModifierShape::Box {
                half_extents: Vector3::splat(2.0),
            },
        },
    );
    app.world.add_component(modifier, WorldTransform3D::default());
    settle_auto_bake(&mut app);
    let base_builds = scene_builds(&app.world);

    for step in 1..=60 {
        set_world_x(&mut app, obstacle, step as f32);
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), base_builds);
    }
    for _ in 1..30 {
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), base_builds);
    }
    tick_once(&mut app);
    assert_eq!(scene_builds(&app.world), base_builds + 1);
    settle_auto_bake(&mut app);

    for step in 1..=60 {
        set_world_x(&mut app, modifier, step as f32);
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), base_builds + 1);
    }
    for _ in 1..30 {
        tick_once(&mut app);
        assert_eq!(scene_builds(&app.world), base_builds + 1);
    }
    tick_once(&mut app);
    assert_eq!(scene_builds(&app.world), base_builds + 2);
    settle_auto_bake(&mut app);
}

#[test]
fn unrelated_moving_entities_evaluate_zero_navigation_entities() {
    let mut app = app();
    spawn_floor(&mut app, None);
    settle_auto_bake(&mut app);

    let others: Vec<Entity> = (0..64)
        .map(|i| {
            let entity = app.world.spawn();
            app.world.add_component(
                entity,
                Transform3D::identity()
                    .with_local_position(Vector3::new(i as f32, 20.0, 0.0))
                    .to_world(),
            );
            entity
        })
        .collect();

    let eval_count = |world: &World| {
        world
            .get_resource::<AutoBakeState3D>()
            .map_or(0, |state| state.evaluated_entities)
    };
    assert_eq!(eval_count(&app.world), 0);

    for step in 1..=20 {
        for (i, &entity) in others.iter().enumerate() {
            let mut wt = app.world.get_component_mut::<WorldTransform3D>(entity).unwrap();
            *wt = Transform3D::identity()
                .with_local_position(Vector3::new(i as f32, 20.0, step as f32))
                .to_world();
        }
        tick_once(&mut app);
        assert_eq!(
            eval_count(&app.world),
            0,
            "moving entities without any navigation component must evaluate 0 entities (step {step})"
        );
    }
}
