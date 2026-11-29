use acacia_app::Time;
use acacia_ecs::{FixedTimestep, Phase, Resource, system::param::ResMut};

use super::*;

#[derive(Default)]
struct FixedTicks(u32);

impl Resource for FixedTicks {}

fn count_fixed_tick(mut ticks: ResMut<FixedTicks>) {
    ticks.0 += 1;
}

fn observe_ticks(backend: &mut RuntimePlayBackend) {
    let app = backend.play_session_mut().unwrap().app_mut();
    app.world.insert_resource(FixedTicks::default());
    app.add_system(Phase::FixedUpdate, count_fixed_tick);
}

fn ticks(backend: &RuntimePlayBackend) -> u32 {
    backend
        .play_session()
        .unwrap()
        .world()
        .resource::<FixedTicks>()
        .0
}

#[test]
fn controlled_frames_execute_zero_one_or_multiple_fixed_ticks() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    let world = falling_body_world(10.0);
    for (frame_delta_secs, expected_ticks) in [(0.0078125, 0), (0.03125, 1), (0.09375, 3)] {
        let mut backend = RuntimePlayBackend::new(LINKED);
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
        let world = backend.play_session().unwrap().world();
        assert_eq!(world.resource::<Time>().delta_secs(), frame_delta_secs);
        assert_eq!(
            world.resource::<Time>().total_secs(),
            f64::from(frame_delta_secs)
        );
        assert_eq!(world.resource::<Time>().frame_count(), 1);
        assert_eq!(world.resource::<FixedTimestep>().fixed_delta_secs, 0.03125);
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
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    write_test_setting(
        project.path(),
        "settings/project/physics.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    let mut backend = RuntimePlayBackend::new(LINKED);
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
    let world = backend.play_session().unwrap().world();
    assert_eq!(world.resource::<FixedTimestep>().fixed_delta_secs, 0.03125);
    assert_eq!(
        world
            .resource::<acacia_physics3d::PhysicsConfig3D>()
            .fixed_timestep,
        0.03125
    );
    backend.exit().unwrap();
}

#[test]
fn controlled_clock_override_replaces_authored_fixed_rate_only() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    write_test_setting(
        project.path(),
        "settings/project/physics.acaciadata",
        "fixed_timestep = 0.03125\n",
    );
    let mut backend = RuntimePlayBackend::new(LINKED);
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
    let world = backend.play_session().unwrap().world();
    assert_eq!(world.resource::<Time>().delta_secs(), 0.0625);
    assert_eq!(
        world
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
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    let world = falling_body_world(10.0);
    let run = |segments: &[u32]| {
        let mut backend = RuntimePlayBackend::new(LINKED);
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
        let world = backend.play_session().unwrap().world();
        let result = (
            ticks(&backend),
            body_y(&backend.snapshot().unwrap()),
            world.resource::<FixedTimestep>().accumulator,
            world.resource::<Time>().total_secs(),
            world.resource::<Time>().frame_count(),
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

#[cfg(feature = "acacia-physics2d")]
#[test]
fn conflicting_authored_fixed_rates_fail_entry_and_release_the_session() {
    crate::initialize_editor_registry();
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
    let mut backend = RuntimePlayBackend::new(&["acacia-physics3d", "acacia-physics2d"]);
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
