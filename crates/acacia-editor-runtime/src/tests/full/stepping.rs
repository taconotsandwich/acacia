use super::*;

#[test]
fn send_command_without_session_errors() {
    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .send_command("ChessGame", "Command", "e2e4")
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn send_input_without_session_errors() {
    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .send_input(acacia_editor_play::PlayInput::Keys(vec![
            "ArrowRight".to_string()
        ]))
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn stepping_advances_simulation_observably() {
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let stepped = backend.step(60).unwrap();
    assert_eq!(stepped.frame, 60);

    let after = backend.snapshot().unwrap();
    assert!(
        body_y(&after) < 10.0,
        "body should have fallen under gravity after 60 steps, y = {}",
        body_y(&after)
    );
}

#[test]
fn play_is_deterministic_across_runs() {
    let run = || {
        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, Path::new(".")).unwrap();
        backend.step(120).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    let first = run();
    let second = run();
    assert!(
        (first - second).abs() < 1e-6,
        "identical world + steps must yield identical state: {first} vs {second}"
    );
    // Sanity: the deterministic value is an actual fall, not the start.
    assert!(first < 10.0);
}

#[test]
fn editor_play_stack_steps_physics_once_per_fixed_tick() {
    // The editor builds its physics-only play app through two paths that both
    // add the physics plugin: `build_app` (the base physics stack) and, when the
    // project manifest selects a physics package, `apply_project_engine_packages`
    // (see `backend.rs::enter`). `App::add_plugin` does not deduplicate, so
    // before the plugin idempotency guard this registered every physics system
    // twice and stepped the simulation twice per FixedUpdate tick. Assert the
    // stacked path produces the same trajectory as a single registration.
    let world = falling_body_world(10.0);

    // Reference: a project whose manifest selects no physics package, so only
    // `build_app`'s base stack registers physics -- exactly one step per tick.
    let reference_y = {
        let project = tempfile::tempdir().unwrap();
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, project.path()).unwrap();
        backend.step(30).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    // Subject: a project that selects the 3D physics package, exercising the
    // `build_app` + `apply_project_engine_packages` double path. With the guard
    // in place the second `PhysicsPlugin3D::build` is a no-op, so the body must
    // follow the identical single-step trajectory.
    let subject_y = {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), &["acacia-physics3d"], "");
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, project.path()).unwrap();
        backend.step(30).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    assert!(
        (subject_y - reference_y).abs() < 1e-6,
        "editor play stack must step physics exactly once per FixedUpdate tick; \
         selecting the physics package altered the trajectory \
         (subject y = {subject_y}, single-registration reference y = {reference_y}) -- \
         physics is being registered twice"
    );
    // Sanity: the body actually fell, so the equality above is meaningful.
    assert!(
        subject_y < 10.0,
        "body should fall under gravity, y was {subject_y}"
    );
}

#[test]
fn controlled_timestep_changes_the_observed_physics_trajectory() {
    let run = |timestep_secs| {
        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new();
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta_secs: timestep_secs,
                fixed_delta_secs: Some(timestep_secs),
            })
            .unwrap();
        backend.enter(&world, Path::new(".")).unwrap();
        backend.step(60).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    let sixty_hz_y = run(1.0 / 60.0);
    let one_twenty_hz_y = run(1.0 / 120.0);

    assert!(
        sixty_hz_y < one_twenty_hz_y,
        "60 one-sixtieth-second ticks must fall farther than 60 one-one-hundred-twentieth-second ticks: \
         60 Hz y={sixty_hz_y}, 120 Hz y={one_twenty_hz_y}"
    );
    assert!(
        one_twenty_hz_y < 10.0,
        "the shorter controlled run must still execute real gravity, y={one_twenty_hz_y}"
    );
}

#[test]
fn controlled_timestep_rejects_non_physical_values_exactly() {
    let mut backend = RuntimePlayBackend::new();
    let PlayError::Backend(message) = backend
        .set_controlled_clock(ControlledClock {
            frame_delta_secs: 0.0,
            fixed_delta_secs: Some(0.0),
        })
        .expect_err("a zero runtime timestep must be rejected")
    else {
        panic!("zero timestep must produce a backend validation error");
    };
    assert_eq!(
        message,
        "controlled runtime frame delta must be finite and between 0.00001 and 0.1 seconds, found 0"
    );
}
