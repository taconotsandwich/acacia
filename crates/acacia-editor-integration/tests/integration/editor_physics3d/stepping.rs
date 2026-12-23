use super::*;

#[test]
fn stepping_advances_simulation_observably() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new(LINKED);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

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
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    let run = || {
        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new(LINKED);
        backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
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
    crate::initialize_editor_registry();
    let world = falling_body_world(10.0);
    let reference_y = {
        let mut app = physics_app();
        acacia_node::load_node_file_into_world(&mut app.world, &world).unwrap();
        let entity = app.world.lookup_by_id(world.nodes[0].id).unwrap();
        for _ in 0..30 {
            app.update();
        }
        let y = app
            .world
            .get_component::<Transform3D>(entity)
            .unwrap()
            .local_position()
            .y;
        app.shutdown().unwrap();
        y
    };
    let subject_y = {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), LINKED, "");
        let mut backend = RuntimePlayBackend::new(LINKED);
        backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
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
    assert!(subject_y < 10.0, "body should fall under gravity, y was {subject_y}");
}

#[test]
fn controlled_timestep_changes_the_observed_physics_trajectory() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    let run = |timestep_secs| {
        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new(LINKED);
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta: timestep_secs,
                fixed_delta: Some(timestep_secs),
            })
            .unwrap();
        backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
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
