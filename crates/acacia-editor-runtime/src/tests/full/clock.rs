use acacia_app::Time;
use acacia_ecs::{system::param::ResMut, FixedTimestep, Phase, Resource};

use super::*;

#[derive(Default)]
struct FixedTicks(u32);

impl Resource for FixedTicks {}

fn count_fixed_tick(mut ticks: ResMut<FixedTicks>) {
    ticks.0 += 1;
}

fn observe_ticks(backend: &mut RuntimePlayBackend) {
    let app = &mut backend.session.as_mut().unwrap().app;
    app.world.insert_resource(FixedTicks::default());
    app.add_system(Phase::FixedUpdate, count_fixed_tick);
}

fn ticks(backend: &RuntimePlayBackend) -> u32 {
    backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .resource::<FixedTicks>()
        .0
}

#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn normal_play_input_uses_the_current_frame_delta() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-input"], "");
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    let mut previous_input_time = 0.0;
    for _ in 0..3 {
        backend.step(1).unwrap();
        let app = &backend.session.as_ref().unwrap().app;
        let input_time = app.world.resource::<InputResource>().time;
        let delta = f64::from(app.world.resource::<Time>().delta_secs());
        assert_eq!(input_time, previous_input_time + delta);
        previous_input_time = input_time;
    }
    backend.exit().unwrap();
}

#[test]
fn controlled_frames_execute_zero_one_or_multiple_fixed_ticks() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    let world = falling_body_world(10.0);
    for (frame_delta_secs, expected_ticks) in [(0.0078125, 0), (0.03125, 1), (0.09375, 3)] {
        let mut backend = RuntimePlayBackend::new();
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta_secs,
                fixed_delta_secs: Some(0.03125),
            })
            .unwrap();
        backend.enter(&world, project.path()).unwrap();
        observe_ticks(&mut backend);

        assert_eq!(backend.step(1).unwrap().frame, 1);
        assert_eq!(ticks(&backend), expected_ticks);
        let app = &backend.session.as_ref().unwrap().app;
        assert_eq!(app.world.resource::<Time>().delta_secs(), frame_delta_secs);
        assert_eq!(
            app.world.resource::<Time>().total_secs(),
            f64::from(frame_delta_secs)
        );
        assert_eq!(app.world.resource::<Time>().frame_count(), 1);
        assert_eq!(
            app.world.resource::<FixedTimestep>().fixed_delta_secs,
            0.03125
        );
        if expected_ticks == 0 {
            assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
        } else {
            assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
        }
        backend.exit().unwrap();
    }
}

#[test]
fn controlled_clock_preserves_authored_physics_rate_without_override() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    write_test_setting(
        project.path(),
        "settings/project/physics.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    let mut backend = RuntimePlayBackend::new();
    backend
        .set_controlled_clock(ControlledClock {
            frame_delta_secs: 0.015625,
            fixed_delta_secs: None,
        })
        .unwrap();
    backend
        .enter(&falling_body_world(10.0), project.path())
        .unwrap();
    observe_ticks(&mut backend);

    backend.step(1).unwrap();
    assert_eq!(ticks(&backend), 0);
    assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
    backend.step(1).unwrap();
    assert_eq!(ticks(&backend), 1);
    assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
    let app = &backend.session.as_ref().unwrap().app;
    assert_eq!(
        app.world.resource::<FixedTimestep>().fixed_delta_secs,
        0.03125
    );
    assert_eq!(
        app.world
            .resource::<acacia_physics3d::PhysicsConfig3D>()
            .fixed_timestep,
        0.03125
    );
    backend.exit().unwrap();
}

#[test]
fn controlled_clock_override_replaces_authored_fixed_rate_only() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    write_test_setting(
        project.path(),
        "settings/project/physics.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    let mut backend = RuntimePlayBackend::new();
    let clock = ControlledClock {
        frame_delta_secs: 0.0625,
        fixed_delta_secs: Some(0.015625),
    };
    backend.set_controlled_clock(clock).unwrap();
    backend
        .enter(&falling_body_world(10.0), project.path())
        .unwrap();
    observe_ticks(&mut backend);

    backend.step(1).unwrap();
    assert_eq!(ticks(&backend), 4);
    let app = &backend.session.as_ref().unwrap().app;
    assert_eq!(app.world.resource::<Time>().delta_secs(), 0.0625);
    assert_eq!(
        app.world
            .resource::<acacia_physics3d::PhysicsConfig3D>()
            .fixed_timestep,
        0.015625
    );
    assert!(matches!(
        backend.set_controlled_clock(clock),
        Err(PlayError::AlreadyActive)
    ));
    backend.exit().unwrap();
}

#[test]
fn segmented_controlled_steps_preserve_remainder_and_observable_state() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-physics3d"], "");
    let world = falling_body_world(10.0);
    let run = |segments: &[u32]| {
        let mut backend = RuntimePlayBackend::new();
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta_secs: 0.0078125,
                fixed_delta_secs: Some(0.03125),
            })
            .unwrap();
        backend.enter(&world, project.path()).unwrap();
        observe_ticks(&mut backend);
        for frames in segments {
            backend.step(*frames).unwrap();
        }
        let app = &backend.session.as_ref().unwrap().app;
        let result = (
            ticks(&backend),
            body_y(&backend.snapshot().unwrap()),
            app.world.resource::<FixedTimestep>().accumulator,
            app.world.resource::<Time>().total_secs(),
            app.world.resource::<Time>().frame_count(),
        );
        backend.exit().unwrap();
        result
    };

    let continuous = run(&[61]);
    assert_eq!(continuous, run(&[1, 28, 32]));
    assert_eq!(continuous.0, 15);
    assert!(continuous.1 < 10.0);
    assert_eq!(continuous.2, 0.0078125);
    assert_eq!(continuous.3, 61.0 * 0.0078125);
    assert_eq!(continuous.4, 61);
}

#[test]
fn invalid_clock_override_preserves_the_previous_valid_configuration() {
    let mut backend = RuntimePlayBackend::new();
    let valid = ControlledClock {
        frame_delta_secs: 0.01,
        fixed_delta_secs: None,
    };
    backend.set_controlled_clock(valid).unwrap();
    for value in [0.0, -0.01, f32::NAN, f32::INFINITY, 0.2] {
        for clock in [
            ControlledClock {
                frame_delta_secs: value,
                fixed_delta_secs: None,
            },
            ControlledClock {
                frame_delta_secs: 0.01,
                fixed_delta_secs: Some(value),
            },
        ] {
            assert!(backend.set_controlled_clock(clock).is_err());
            assert_eq!(backend.controlled_clock(), Some(valid));
        }
    }
}

#[cfg(feature = "editor-package-acacia-physics2d")]
#[test]
fn conflicting_authored_fixed_rates_fail_entry_and_release_the_session() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &["acacia-physics3d", "acacia-physics2d"],
        "",
    );
    write_test_setting(
        project.path(),
        "settings/project/physics.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    write_test_setting(
        project.path(),
        "settings/project/physics2d.acaciadata",
        "fixed_timestep = 0.015625\n",
    );
    let mut backend = RuntimePlayBackend::new();
    backend
        .set_controlled_clock(ControlledClock {
            frame_delta_secs: 0.015625,
            fixed_delta_secs: None,
        })
        .unwrap();
    let world = falling_body_world(10.0);

    let error = backend.enter(&world, project.path()).unwrap_err();
    assert!(error.to_string().contains("must share one fixed_timestep"));
    assert!(!backend.is_active());

    write_test_setting(
        project.path(),
        "settings/project/physics2d.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    backend.enter(&world, project.path()).unwrap();
    observe_ticks(&mut backend);
    backend.step(2).unwrap();
    assert_eq!(ticks(&backend), 1);
    backend.exit().unwrap();
}
