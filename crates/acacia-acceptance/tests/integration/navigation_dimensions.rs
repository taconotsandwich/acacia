//! Navigation 2D and 3D in one app: the shared base resources, and an
//! avoidance simulation per dimension.

use acacia_app::{App, Time};
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, GlobalTransform2D, GlobalTransform3D, LocalTransform3D};
use acacia_navigation::debug::NavDebugConfig;
use acacia_navigation_core::Avoidance3D;
use acacia_navigation2d::{Avoidance2D, NavMeshAgent2D, NavigationPlugin2D};
use acacia_navigation3d::{NavMeshAgent3D, NavigationPlugin3D};
use glam::{Vec2, Vec3};

const FIXED_DT: f32 = 1.0 / 60.0;

fn make_app() -> App {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_plugin(NavigationPlugin2D);
    app
}

fn make_stepped_app() -> App {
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

fn in_rvo_2d(app: &App, entity: Entity) -> bool {
    app.world
        .resource::<Avoidance2D>()
        .simulation
        .get_velocity(entity)
        .is_some()
}

fn in_rvo_3d(app: &App, entity: Entity) -> bool {
    app.world
        .resource::<Avoidance3D>()
        .simulation
        .get_velocity(entity)
        .is_some()
}

#[test]
fn adding_both_dimension_plugins_preserves_shared_resources() {
    let mut app = make_app();
    app.world.resource_mut::<NavDebugConfig>().enabled = false;

    app.add_plugin(NavigationPlugin3D);

    assert!(!app.world.resource::<NavDebugConfig>().enabled);
    app.update();
}

#[test]
fn each_dimension_releases_only_its_own_agents() {
    let mut app = make_stepped_app();
    app.add_plugin(NavigationPlugin3D);
    let agent_2d = spawn_agent_2d(&mut app, Vec2::new(2.0, 2.0));
    let agent_3d = spawn_agent_3d(&mut app, Vec3::new(7.0, 0.0, 7.0));
    tick(&mut app);
    assert!(in_rvo_2d(&app, agent_2d));
    assert!(in_rvo_3d(&app, agent_3d));
    assert!(
        !in_rvo_3d(&app, agent_2d),
        "a 2D agent is not in 3D avoidance"
    );
    assert!(
        !in_rvo_2d(&app, agent_3d),
        "a 3D agent is not in 2D avoidance"
    );

    app.world
        .set_component_enabled::<NavMeshAgent2D>(agent_2d, false);
    tick(&mut app);
    assert!(!in_rvo_2d(&app, agent_2d));
    assert!(
        in_rvo_3d(&app, agent_3d),
        "a 3D agent stays when a 2D agent leaves"
    );

    app.world
        .set_component_enabled::<NavMeshAgent2D>(agent_2d, true);
    app.world
        .set_component_enabled::<NavMeshAgent3D>(agent_3d, false);
    tick(&mut app);
    assert!(
        in_rvo_2d(&app, agent_2d),
        "a 2D agent stays when a 3D agent leaves"
    );
    assert!(!in_rvo_3d(&app, agent_3d));
}
