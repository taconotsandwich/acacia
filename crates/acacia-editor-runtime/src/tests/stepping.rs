use super::*;
use acacia_core::Vector3;

#[test]
fn send_command_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend.send_command("ChessGame", "Command", "e2e4").unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn send_input_without_session_errors() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let err = backend
        .send_input(acacia_editor_play::PlayInput::Keys(vec!["ArrowRight".to_string()]))
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn controlled_timestep_rejects_non_physical_values_exactly() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let PlayError::Backend(message) = backend
        .set_controlled_clock(ControlledClock {
            frame_delta: 0.0,
            fixed_delta: Some(0.0),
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

#[cfg(feature = "presentation")]
#[test]
fn active_session_updates_screen_rejects_late_present_and_commands_without_scripts() {
    let project = no_package_project();
    let world = node_world_at(1.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    assert!(!backend.scripts_loaded());

    let cmd_err = backend.send_command("Game.Test", "Command", "go").unwrap_err();
    assert!(
        cmd_err.to_string().contains("no managed scripts are running"),
        "{cmd_err}"
    );

    let target = acacia_editor_play::PresentTarget {
        ring_path: project.path().join("frame-ring"),
        descriptor: acacia_editor_play::FrameDescriptor::new(1, 320, 240).unwrap(),
        scale: 1.0,
    };
    let present_err = backend.set_present(target).unwrap_err();
    assert!(present_err.to_string().contains("without a Game View"), "{present_err}");

    let requested = PlayViewport {
        width: 640,
        height: 360,
        scale_factor: 2.0,
        focused: false,
    };
    backend.set_viewport(requested).unwrap();
    let state = backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .resource::<acacia_window::WindowState>();
    assert_eq!(state.width, 640);
    assert_eq!(state.height, 360);
    assert_eq!(state.scale_factor, 2.0);
    assert!(!state.focused);
}

#[test]
fn load_scripting_returns_none_without_managed_assembly() {
    let scripts_dir = tempfile::tempdir().unwrap();
    let mut app = RuntimePlayBackend::build_app();
    let state = RuntimePlayBackend::load_scripting(&mut app, scripts_dir.path(), &[]).unwrap();
    assert!(state.is_none());
}

#[test]
fn reentering_after_mutated_play_discards_prior_session_state() {
    use acacia_ecs::Phase;

    fn advance_height_system(world: &mut acacia_ecs::World) {
        let entity = world.entities().next().expect("single node entity");
        if let Some(mut transform) = world.get_component_mut::<Transform3D>(entity) {
            let pos = transform.local_position();
            transform.set_local_position(Vector3::new(pos.x, pos.y - 0.1, pos.z));
        }
    }

    let project = no_package_project();
    let authored = node_world_at(10.0);
    let authored_pos_bits = authored.nodes[0]
        .transform_3d
        .as_ref()
        .unwrap()
        .position
        .map(f32::to_bits);

    let mut backend = RuntimePlayBackend::new(&[]);
    let first_entered = backend
        .enter_with(PlaySessionStart::new(&authored, project.path()), |app| {
            app.add_exclusive_system(Phase::FixedUpdate, advance_height_system);
            Ok(())
        })
        .unwrap();
    assert_eq!(first_entered.frame, 0);

    let stepped = backend.step(60).unwrap();
    assert_eq!(stepped.frame, 60);
    let prior_snapshot = backend.snapshot().unwrap();
    let prior_pos_bits = prior_snapshot.nodes[0]
        .transform_3d
        .as_ref()
        .unwrap()
        .position
        .map(f32::to_bits);
    assert_ne!(
        prior_pos_bits, authored_pos_bits,
        "prior session must mutate position before reset is tested"
    );

    backend.exit().unwrap();
    assert!(!backend.is_active());

    let fresh_entered = backend.enter(PlaySessionStart::new(&authored, project.path())).unwrap();
    assert_eq!(fresh_entered.frame, 0);
    assert!(backend.is_active());
    let fresh_snapshot = backend.snapshot().unwrap();
    assert_eq!(
        fresh_snapshot, authored,
        "fresh session snapshot must match authored state exactly"
    );
    let fresh_pos_bits = fresh_snapshot.nodes[0]
        .transform_3d
        .as_ref()
        .unwrap()
        .position
        .map(f32::to_bits);
    assert_ne!(
        fresh_pos_bits, prior_pos_bits,
        "prior session frame-60 transform must be absent after reset"
    );
    backend.exit().unwrap();
}

#[test]
fn five_frame_session_preserves_authored_world_name_and_root_nodes() {
    let project = no_package_project();
    let mut world = node_world_at(0.0);
    world.header.name = "main".to_string();
    world.nodes[0].name = "Root".into();

    let mut backend = RuntimePlayBackend::new(&[]);
    let entered = backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    assert_eq!(entered.frame, 0);

    let stepped = backend.step(5).unwrap();
    assert_eq!(stepped.frame, 5);
    assert!(backend.is_active());

    let readback = backend.snapshot().unwrap();
    assert_eq!(readback.header.name, "main");
    let roots: Vec<&str> = readback
        .nodes
        .iter()
        .filter(|node| node.parent.is_none())
        .map(|node| node.name.as_ref())
        .collect();
    assert_eq!(roots, vec!["Root"]);
    backend.exit().unwrap();
}
