//! 2D agents on the 2D world's navmeshes and in its RVO simulation.

use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector2};
use acacia_ecs::{FixedTimestep, Transform2D};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation2d::{Avoidance2D, NavMesh2D, NavMeshAgent2D, NavigationPlugin2D, NavigationWorld2D};
use glam::Vec2;

const FIXED_DT: f32 = 1.0 / 60.0;

fn make_app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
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
    let mut timestep = app.world.resource_mut::<FixedTimestep>();
    timestep.accumulator = FIXED_DT;
    timestep.delta_secs = FIXED_DT;
    app.update();
}

fn spawn_agent_2d(app: &mut App, position: Vec2) -> Entity {
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE),
    );
    app.world.insert(entity, NavMeshAgent2D::default());
    entity
}

fn rvo_agent_count(app: &App) -> usize {
    app.world.resource::<Avoidance2D>().simulation.agent_count()
}

fn in_rvo(app: &App, entity: Entity) -> bool {
    app.world
        .resource::<Avoidance2D>()
        .simulation
        .velocity(entity)
        .is_some()
}

#[test]
fn an_agent_plans_on_the_2d_world_nav_mesh() {
    let mut app = make_app();
    let strip = vec![
        Vec2::ZERO,
        Vec2::new(10.0, 0.0),
        Vec2::new(10.0, 2.0),
        Vec2::new(0.0, 2.0),
    ];
    let nav_mesh = NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), &[(strip, 0)]).expect("valid strip");
    acacia_navigation2d::engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(0),
        nav_mesh,
    );
    let entity = spawn_agent_2d(&mut app, Vec2::new(1.0, 1.0));
    let goal = Vec2::new(9.0, 1.0);
    app.world
        .get_component_mut::<NavMeshAgent2D>(entity)
        .unwrap()
        .set_destination(goal.to_script())
        .unwrap();

    tick(&mut app);

    let agent = app.world.get_component::<NavMeshAgent2D>(entity).unwrap();
    let end = agent.path().waypoints().last().copied();
    assert!(
        end.is_some_and(|end| end.distance(goal.to_script()) < 1e-4),
        "path should end at the goal, got {end:?}"
    );
    assert!(agent.velocity().x > 0.0, "the agent should head for the goal");
}

#[test]
fn default_agent_turns_at_120_degrees_per_second() {
    let mut app = make_app();
    let strip = vec![
        Vec2::ZERO,
        Vec2::new(10.0, 0.0),
        Vec2::new(10.0, 2.0),
        Vec2::new(0.0, 2.0),
    ];
    let nav_mesh = NavMesh2D::from_convex_polygons(NavAgentTypeId::new(0), &[(strip, 0)]).expect("valid strip");
    acacia_navigation2d::engine::load_nav_mesh(
        &mut app.world.resource_mut::<NavigationWorld2D>(),
        NavAgentTypeId::new(0),
        nav_mesh,
    );

    // The agent starts facing +Y and heads for a goal along +X, a quarter
    // turn away, so one fixed step turns it by the default rate times the
    // step instead of snapping it onto its heading.
    let start = Vec2::new(1.0, 1.0);
    let facing = std::f32::consts::FRAC_PI_2;
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Transform2D::identity()
            .with_local_position(start.to_script())
            .with_local_rotation(facing),
    );
    app.world
        .insert(entity, acacia_ecs::engine::world_transform_2d(start, facing, Vec2::ONE));
    let mut agent = NavMeshAgent2D::default();
    agent.set_avoidance_enabled(false);
    agent.set_acceleration(100.0).unwrap();
    agent.set_destination(Vector2::new(9.0, 1.0)).unwrap();
    app.world.insert(entity, agent);

    tick(&mut app);

    let rotation = app.world.get_component::<Transform2D>(entity).unwrap().local_rotation();
    let turned = facing - rotation;
    let expected = 120f32.to_radians() * FIXED_DT;
    assert!(
        (turned - expected).abs() < 1e-4,
        "one step turned {} degrees; expected {}",
        turned.to_degrees(),
        expected.to_degrees()
    );
}

#[test]
fn a_disabled_or_despawned_agent_leaves_the_avoidance_simulation() {
    let mut app = make_app();
    let disabled = spawn_agent_2d(&mut app, Vec2::new(2.0, 2.0));
    let despawned = spawn_agent_2d(&mut app, Vec2::new(7.0, 7.0));
    tick(&mut app);
    assert_eq!(rvo_agent_count(&app), 2);

    assert!(app.world.set_component_enabled::<NavMeshAgent2D>(disabled, false));
    assert!(app.world.despawn(despawned));
    tick(&mut app);
    assert!(!in_rvo(&app, disabled));
    assert_eq!(rvo_agent_count(&app), 0);

    assert!(app.world.set_component_enabled::<NavMeshAgent2D>(disabled, true));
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
        .set_avoidance_enabled(false);
    tick(&mut app);
    assert!(!in_rvo(&app, entity));
}

#[test]
fn move_by_offsets_transform_without_clearing_destination() {
    let mut app = make_app();
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Transform2D::identity().with_local_position(Vector2::new(2.0, 3.0)),
    );
    app.world.insert(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(2.0, 3.0), 0.0, glam::Vec2::ONE),
    );
    let mut agent = NavMeshAgent2D::default();
    agent.set_destination(Vector2::new(8.0, 9.0)).unwrap();
    agent.move_by(Vector2::new(1.5, -2.0)).unwrap();
    agent.move_by(Vector2::new(0.5, 1.0)).unwrap();
    app.world.insert(entity, agent);

    tick(&mut app);

    assert_eq!(
        app.world.get_component::<Transform2D>(entity).unwrap().local_position(),
        Vector2::new(4.0, 2.0)
    );
    assert_eq!(
        app.world.get_component::<NavMeshAgent2D>(entity).unwrap().destination(),
        Some(Vec2::new(8.0, 9.0)).to_script()
    );

    // Subsequent ticks do not re-apply the consumed offset.
    tick(&mut app);
    assert_eq!(
        app.world.get_component::<Transform2D>(entity).unwrap().local_position(),
        Vector2::new(4.0, 2.0)
    );
}
