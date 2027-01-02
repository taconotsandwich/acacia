use super::*;
use acacia_core::ClockId;
use acacia_ecs::transform3d::Transform3D;

enum Driver {
    Game,
    Real,
    Custom { scale: f32, paused: bool },
}

/// How far a ten second tween from 0 to 1 moves in one fixed step of 0.1 s.
fn moved_in_one_fixed_step(game_scale: f32, game_paused: bool, driver: Driver) -> f32 {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let mut time = acacia_app::engine::TimeState::new().into_time();
    time.set_time_scale(game_scale).unwrap();
    time.set_paused(game_paused);
    let clock = match driver {
        Driver::Game => TweenClock::GAME,
        Driver::Real => TweenClock::REAL,
        Driver::Custom { scale, paused } => {
            let id = ClockId::new("slowmo").unwrap();
            time.add_clock(id).unwrap();
            time.set_clock_scale(id, scale).unwrap();
            time.set_clock_paused(id, paused).unwrap();
            TweenClock::Clock(id)
        }
    };
    world.insert_resource(time);
    let mut fixed = FixedTimestep::new();
    fixed.fixed_delta_secs = 0.1;
    world.insert_resource(fixed);
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let clip = crate::TweenClip::to(
        crate::TweenTarget::local_position_3d(entity).unwrap(),
        acacia_core::Vector3::UNIT_X,
        10.0,
        crate::TweenSettings {
            clock,
            update_phase: TweenUpdatePhase::FixedUpdate,
            ..Default::default()
        },
    )
    .unwrap();
    crate::engine::clip_play(&clip, &mut world).unwrap();

    advance(&mut world, TweenUpdatePhase::FixedUpdate);

    world.get_component::<Transform3D>(entity).unwrap().local_position().x
}

fn assert_moved(moved: f32, expected: f32, what: &str) {
    assert!(
        (moved - expected).abs() < 1e-6,
        "{what} moved {moved} in one fixed step, expected {expected}"
    );
}

#[test]
fn a_custom_clock_advances_a_fixed_step_by_its_own_scale() {
    let custom = |scale, paused| moved_in_one_fixed_step(1.0, false, Driver::Custom { scale, paused });

    assert_moved(custom(1.0, false), 0.01, "a clock at scale 1");
    assert_moved(custom(2.0, false), 0.02, "a clock at scale 2");
    assert_moved(custom(0.5, false), 0.005, "a clock at scale 0.5");
    assert_moved(custom(2.0, true), 0.0, "a paused clock");
}

#[test]
fn a_fixed_step_stands_for_the_step_over_the_game_scale_in_real_time() {
    assert_moved(
        moved_in_one_fixed_step(2.0, false, Driver::Game),
        0.01,
        "the game clock",
    );
    assert_moved(
        moved_in_one_fixed_step(2.0, false, Driver::Real),
        0.005,
        "the real clock",
    );
    assert_moved(
        moved_in_one_fixed_step(
            2.0,
            false,
            Driver::Custom {
                scale: 1.0,
                paused: false,
            },
        ),
        0.005,
        "a clock at scale 1",
    );
    assert_moved(
        moved_in_one_fixed_step(
            2.0,
            false,
            Driver::Custom {
                scale: 3.0,
                paused: false,
            },
        ),
        0.015,
        "a clock at scale 3",
    );
}

#[test]
fn a_fixed_step_taken_while_the_game_clock_stands_still_is_the_step_in_real_time() {
    assert_moved(
        moved_in_one_fixed_step(1.0, true, Driver::Real),
        0.01,
        "the real clock with the game paused",
    );
    assert_moved(
        moved_in_one_fixed_step(0.0, false, Driver::Real),
        0.01,
        "the real clock with the game at scale 0",
    );
    assert_moved(
        moved_in_one_fixed_step(
            0.0,
            false,
            Driver::Custom {
                scale: 2.0,
                paused: false,
            },
        ),
        0.02,
        "a clock at scale 2 with the game at scale 0",
    );
}
