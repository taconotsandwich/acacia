use super::*;
use crate::authority::components::{Health, Velocity};
use crate::authority::validator::{ValidationStats, ValidatorRegistry};
use crate::core::net::ConnectionId;
use acacia_core::Vector3;
use acacia_ecs::{Transform3D, World};

fn world_with_defaults() -> World {
    let mut w = World::new();
    w.register_component::<NetworkOwner>("NetworkOwner");
    w.register_component::<Transform3D>("Transform3D");
    w.register_component::<Velocity>("Velocity");
    w.register_component::<Health>("Health");
    w.insert_resource({
        let mut r = ValidatorRegistry::new();
        register_default_validators(&mut r);
        r
    });
    w.insert_resource(ValidationBaseline::new());
    w.insert_resource(ValidationStats::default());
    w
}

#[test]
fn validation_skips_unowned_entities() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, Transform3D::identity());
    // First tick to populate the baseline.
    run_validation_once(&mut w, 1.0 / 60.0);
    // No NetworkOwner -> no baseline recorded.
    let bl = w.resource::<ValidationBaseline>();
    assert_eq!(bl.len(), 0);
}

#[test]
fn first_tick_seeds_baseline_no_clamping() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, Transform3D::identity());
    // First tick: no baseline yet, system records the current value
    // and skips validation.
    run_validation_once(&mut w, 1.0 / 60.0);
    let bl = w.resource::<ValidationBaseline>();
    let stored = bl.get_typed::<Transform3D>(e).expect("baseline set");
    assert_eq!(stored.local_position(), Vector3::ZERO);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.baselines_seeded, 1);
}

#[test]
fn speed_hack_rejected_to_baseline() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, Transform3D::identity());

    // Tick 1: seeds baseline at origin.
    run_validation_once(&mut w, 1.0 / 60.0);

    // Teleport: 100m in 1ms. 50 m/s * 0.001s = 0.05 m allowed.
    if let Some(mut t) = w.get_component_mut::<Transform3D>(e) {
        t.set_local_position(Vector3::new(100.0, 0.0, 0.0));
    }
    run_validation(&mut w, 0.001, 50.0, 100.0, 1000.0);

    // Validator rejects -> position restored to baseline (ZERO).
    let after = w.get_component::<Transform3D>(e).expect("present");
    assert_eq!(after.local_position(), Vector3::ZERO);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.rejected, 1);
}

#[test]
fn health_negative_clamped_to_zero() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, Health::full(100.0));

    run_validation_once(&mut w, 1.0 / 60.0);

    if let Some(mut h) = w.get_component_mut::<Health>(e) {
        h.current = -10.0;
    }
    run_validation_once(&mut w, 1.0 / 60.0);
    let after = w.get_component::<Health>(e).expect("present");
    assert_eq!(after.current, 0.0);
    assert_eq!(after.max, 100.0);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.clamped, 1);
}

/// Where an owned entity ends up after the installed pipeline judges a move
/// to `x` made in one frame of `frame_delta` real seconds, with the game
/// clock at `game_scale` or paused.
fn position_after_one_frame_move(frame_delta: f32, game_scale: f32, paused: bool, x: f32) -> f32 {
    let mut app = acacia_app::App::new();
    app.world.register_component::<Transform3D>("Transform3D");
    app.add_plugin(AuthorityPlugin::new());
    let clock = acacia_app::ControlledClock {
        frame_delta,
        fixed_delta: None,
    };
    clock.install(&mut app).unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, NetworkOwner(ConnectionId(1)));
    app.world.add_component(entity, Transform3D::identity());
    clock.advance(&mut app);
    app.update();

    let mut time = app.world.resource_mut::<acacia_app::Time>();
    time.set_time_scale(game_scale).unwrap();
    time.set_paused(paused);
    app.world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_position(Vector3::new(x, 0.0, 0.0));
    clock.advance(&mut app);
    app.update();
    app.world
        .get_component::<Transform3D>(entity)
        .unwrap()
        .local_position()
        .x
}

#[test]
fn a_move_is_judged_against_the_game_time_its_frame_took() {
    // The default limit is 50 m/s of game time.
    let cases = [
        ("30 m/s over a 50 ms frame", 0.05, 1.0, false, 1.5, 1.5),
        ("60 m/s over a 10 ms frame", 0.01, 1.0, false, 0.6, 0.0),
        (
            "40 m/s of game time in a 50 ms frame at double speed",
            0.05,
            2.0,
            false,
            4.0,
            4.0,
        ),
        ("any move while the game is paused", 0.05, 1.0, true, 0.1, 0.0),
    ];
    for (case, frame_delta, game_scale, paused, x, kept_at) in cases {
        assert_eq!(
            position_after_one_frame_move(frame_delta, game_scale, paused, x),
            kept_at,
            "{case}"
        );
    }
}
