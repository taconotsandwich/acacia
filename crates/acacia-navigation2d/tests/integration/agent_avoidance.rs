//! 2D agents in the RVO simulation that 2D and 3D share.

use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, GlobalTransform2D, GlobalTransform3D, LocalTransform3D};
use acacia_navigation_core::RvoSimulation;
use acacia_navigation2d::{NavMeshAgent2D, NavigationPlugin2D};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Vec2, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

fn make_app() -> App {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_resource(FixedTimestep {
        fixed_delta_secs: FIXED_DT,
        max_iterations: 1,
        accumulator: FIXED_DT,
        delta_secs: FIXED_DT,
        in_fixed_update: false,
        tick_count: 0,
    });
    app.add_plugin(NavigationPlugin2D);
    app
}

/// Run exactly one FixedUpdate step.
fn tick(app: &mut App) {
    let timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = FIXED_DT;
    timestep.delta_secs = FIXED_DT;
    app.update();
}

fn spawn_agent_2d(app: &mut App, position: Vec2) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        GlobalTransform2D {
            position,
            ..GlobalTransform2D::default()
        },
    );
    app.world.insert(entity, NavMeshAgent2D::default());
    entity
}

fn spawn_agent_3d(app: &mut App, position: Vec3) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        LocalTransform3D {
            position,
            ..LocalTransform3D::default()
        },
    );
    app.world.insert(
        entity,
        GlobalTransform3D {
            position,
            ..GlobalTransform3D::default()
        },
    );
    app.world.insert(entity, NavMeshAgent3D::default());
    entity
}

fn in_rvo(app: &App, entity: Entity) -> bool {
    app.world
        .resource::<RvoSimulation>()
        .get_velocity(entity)
        .is_some()
}

#[test]
fn a_disabled_or_despawned_agent_leaves_the_avoidance_simulation() {
    let mut app = make_app();
    let disabled = spawn_agent_2d(&mut app, Vec2::new(2.0, 2.0));
    let despawned = spawn_agent_2d(&mut app, Vec2::new(7.0, 7.0));
    tick(&mut app);
    assert_eq!(app.world.resource::<RvoSimulation>().agent_count(), 2);

    assert!(
        app.world
            .set_component_enabled::<NavMeshAgent2D>(disabled, false)
    );
    assert!(app.world.despawn(despawned));
    tick(&mut app);
    assert!(!in_rvo(&app, disabled));
    assert_eq!(app.world.resource::<RvoSimulation>().agent_count(), 0);

    assert!(
        app.world
            .set_component_enabled::<NavMeshAgent2D>(disabled, true)
    );
    tick(&mut app);
    assert!(in_rvo(&app, disabled));
}

#[test]
fn an_agent_that_opts_out_of_avoidance_leaves_the_simulation() {
    let mut app = make_app();
    let entity = spawn_agent_2d(&mut app, Vec2::new(2.0, 2.0));
    tick(&mut app);
    assert!(in_rvo(&app, entity));

    app.world
        .get_component_mut::<NavMeshAgent2D>(entity)
        .unwrap()
        .avoidance_enabled = false;
    tick(&mut app);
    assert!(!in_rvo(&app, entity));
}

#[test]
fn each_dimension_releases_only_its_own_agents() {
    let mut app = make_app();
    app.add_plugin(NavigationPlugin3D);
    let agent_2d = spawn_agent_2d(&mut app, Vec2::new(2.0, 2.0));
    let agent_3d = spawn_agent_3d(&mut app, Vec3::new(7.0, 0.0, 7.0));
    tick(&mut app);
    assert!(in_rvo(&app, agent_2d));
    assert!(in_rvo(&app, agent_3d));

    app.world
        .set_component_enabled::<NavMeshAgent2D>(agent_2d, false);
    tick(&mut app);
    assert!(!in_rvo(&app, agent_2d));
    assert!(
        in_rvo(&app, agent_3d),
        "a 3D agent stays when a 2D agent leaves"
    );

    app.world
        .set_component_enabled::<NavMeshAgent2D>(agent_2d, true);
    app.world
        .set_component_enabled::<NavMeshAgent3D>(agent_3d, false);
    tick(&mut app);
    assert!(
        in_rvo(&app, agent_2d),
        "a 2D agent stays when a 3D agent leaves"
    );
    assert!(!in_rvo(&app, agent_3d));
}
