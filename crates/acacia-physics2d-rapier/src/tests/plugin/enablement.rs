// -------------------------------------------------------------------
// Enablement
// -------------------------------------------------------------------

/// An app that runs one fixed tick per update.
fn ticking_app() -> App {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    app
}

fn spawn_floating(app: &mut App, pos: Vec2) -> Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            gravity_scale: 0.0,
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e, Collider2D::circle(0.5));
    app.world.insert(e, local(pos));
    app.world.insert(e, global(pos));
    e
}

/// Answer `check` about the default 2D world.
fn default_world(
    app: &App,
    check: impl FnOnce(&acacia_physics2d::resources::PhysicsWorld2D) -> bool,
) -> bool {
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    check(worlds.get(WorldId2D(0)).expect("the default 2D world exists"))
}

#[test]
fn a_disabled_collider_leaves_the_simulation_and_returns_on_enable() {
    let mut app = ticking_app();
    let e = spawn_floating(&mut app, Vec2::ZERO);
    app.update();
    assert!(default_world(&app, |world| world.has_collider(e)));

    app.world.set_component_enabled::<Collider2D>(e, false);
    app.update();
    assert!(!default_world(&app, |world| world.has_collider(e)));
    assert!(default_world(&app, |world| world.has_body(e)), "the body keeps simulating");

    app.world.set_component_enabled::<Collider2D>(e, true);
    app.update();
    assert!(default_world(&app, |world| world.has_collider(e)));
}

#[test]
fn a_disabled_collider_leaves_a_script_driven_simulation() {
    let mut app = make_app();
    app.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode2D::Script;
    let e = spawn_floating(&mut app, Vec2::ZERO);
    app.physics_2d_simulate(0.016);
    assert!(default_world(&app, |world| world.has_collider(e)));

    app.world.set_component_enabled::<Collider2D>(e, false);
    app.physics_2d_simulate(0.016);
    assert!(!default_world(&app, |world| world.has_collider(e)));
    assert!(default_world(&app, |world| world.has_body(e)), "the body keeps simulating");

    app.world.set_component_enabled::<Collider2D>(e, true);
    app.physics_2d_simulate(0.016);
    assert!(default_world(&app, |world| world.has_collider(e)));
}

#[test]
fn a_disabled_joint_on_a_body_leaves_the_simulation_and_returns_on_enable() {
    use acacia_physics2d::components::{Joint2D, JointType2D};

    let mut app = ticking_app();
    let body_a = spawn_floating(&mut app, Vec2::ZERO);
    let body_b = spawn_floating(&mut app, Vec2::new(2.0, 0.0));
    app.world.insert(
        body_b,
        Joint2D {
            body_a,
            body_b,
            joint_type: JointType2D::Fixed,
            anchor_a: Vec2::ZERO,
            anchor_b: Vec2::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );
    app.update();
    app.update();
    assert!(default_world(&app, |world| world.has_joint(body_b)));

    app.world.set_component_enabled::<Joint2D>(body_b, false);
    app.update();
    assert!(!default_world(&app, |world| world.has_joint(body_b)));

    app.world.set_component_enabled::<Joint2D>(body_b, true);
    app.update();
    assert!(default_world(&app, |world| world.has_joint(body_b)));
}

/// Spawn two floating bodies and a fixed `Joint2D` between them on a third
/// entity that carries no body of its own.
fn spawn_joint_on_its_own_entity(app: &mut App) -> Entity {
    use acacia_physics2d::components::{Joint2D, JointType2D};

    let body_a = spawn_floating(app, Vec2::ZERO);
    let body_b = spawn_floating(app, Vec2::new(2.0, 0.0));
    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D {
            body_a,
            body_b,
            joint_type: JointType2D::Fixed,
            anchor_a: Vec2::ZERO,
            anchor_b: Vec2::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );
    joint
}

fn backend_joint(app: &App, joint: Entity) -> Option<rapier2d::prelude::ImpulseJointHandle> {
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    worlds
        .get(WorldId2D(0))
        .expect("the default 2D world exists")
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("the default 2D world runs on rapier")
        .lookup_joint(joint)
}

#[test]
fn a_joint_on_its_own_entity_keeps_its_backend_joint_across_ticks() {
    let mut app = ticking_app();
    let joint = spawn_joint_on_its_own_entity(&mut app);
    app.update();
    app.update();
    let inserted = backend_joint(&app, joint).expect("the joint is in the simulation");

    app.update();
    assert_eq!(
        backend_joint(&app, joint),
        Some(inserted),
        "the joint keeps its backend joint instead of being rebuilt each tick"
    );
}

#[test]
fn a_joint_on_its_own_entity_keeps_its_backend_joint_in_a_script_driven_simulation() {
    let mut app = ticking_app();
    app.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode2D::Script;
    let joint = spawn_joint_on_its_own_entity(&mut app);
    // The scheduled sync still runs in script mode and inserts the joint.
    app.update();
    app.update();
    let inserted = backend_joint(&app, joint).expect("the joint is in the simulation");

    app.physics_2d_simulate(0.016);
    assert_eq!(
        backend_joint(&app, joint),
        Some(inserted),
        "the script-driven step keeps the joint instead of dropping it"
    );
}
