use super::*;
use acacia_node::{NODE_FILE_FORMAT, NodeHeader, NodeSettings};
use std::fmt::Debug;

mod backend_contract_suite;
mod backend_equivalence;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod frame_handles;
mod frame_ring;
mod input_diff;
mod inspection;
mod ipc;
mod ipc_backend;
mod play_child;
mod world_diff;

#[derive(Clone, Copy)]
struct StateExpectation {
    state: PlaySessionState,
    active: bool,
    paused: bool,
    enterable: bool,
    stoppable: bool,
    pause_toggleable: bool,
    mode: &'static str,
}

const STATE_EXPECTATIONS: [StateExpectation; 7] = [
    StateExpectation {
        state: PlaySessionState::Stopped,
        active: false,
        paused: false,
        enterable: true,
        stoppable: false,
        pause_toggleable: false,
        mode: "Edit",
    },
    StateExpectation {
        state: PlaySessionState::Starting,
        active: true,
        paused: false,
        enterable: false,
        stoppable: true,
        pause_toggleable: false,
        mode: "Playing",
    },
    StateExpectation {
        state: PlaySessionState::Playing,
        active: true,
        paused: false,
        enterable: false,
        stoppable: true,
        pause_toggleable: true,
        mode: "Playing",
    },
    StateExpectation {
        state: PlaySessionState::Paused,
        active: true,
        paused: true,
        enterable: false,
        stoppable: true,
        pause_toggleable: true,
        mode: "Paused",
    },
    StateExpectation {
        state: PlaySessionState::Stepping,
        active: true,
        paused: false,
        enterable: false,
        stoppable: true,
        pause_toggleable: false,
        mode: "Playing",
    },
    StateExpectation {
        state: PlaySessionState::Stopping,
        active: true,
        paused: false,
        enterable: false,
        stoppable: true,
        pause_toggleable: false,
        mode: "Edit",
    },
    StateExpectation {
        state: PlaySessionState::Failed,
        active: false,
        paused: false,
        enterable: true,
        stoppable: false,
        pause_toggleable: false,
        mode: "Edit",
    },
];

#[test]
fn default_session_state_is_stopped_and_enterable() {
    let state = PlaySessionState::default();

    assert_eq!(state, PlaySessionState::Stopped);
    assert!(state.can_enter());
    assert!(!state.is_active());
}

#[test]
fn session_state_capabilities_and_editor_modes_match_each_phase() {
    for expected in STATE_EXPECTATIONS {
        let state = expected.state;
        assert_eq!(state.is_active(), expected.active, "{state:?} active capability");
        assert_eq!(state.is_paused(), expected.paused, "{state:?} paused projection");
        assert_eq!(state.can_enter(), expected.enterable, "{state:?} enter capability");
        assert_eq!(state.can_stop(), expected.stoppable, "{state:?} stop capability");
        assert_eq!(
            state.can_toggle_pause(),
            expected.pause_toggleable,
            "{state:?} pause-toggle capability"
        );
        assert_eq!(
            state.toggled_pause().is_some(),
            expected.pause_toggleable,
            "{state:?} pause transition availability"
        );
        assert_eq!(state.editor_mode_name(), expected.mode, "{state:?} editor mode");
    }
}

#[test]
fn pause_toggle_round_trips_only_between_playing_and_paused() {
    assert_eq!(
        PlaySessionState::Playing.toggled_pause(),
        Some(PlaySessionState::Paused)
    );
    assert_eq!(
        PlaySessionState::Paused.toggled_pause(),
        Some(PlaySessionState::Playing)
    );

    for state in [
        PlaySessionState::Stopped,
        PlaySessionState::Starting,
        PlaySessionState::Stepping,
        PlaySessionState::Stopping,
        PlaySessionState::Failed,
    ] {
        assert_eq!(state.toggled_pause(), None, "{state:?} must not toggle");
    }
}

#[derive(Debug)]
struct DefaultOnlyBackend;

impl PlayModeBackend for DefaultOnlyBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn empty_world() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: uuid::Uuid::from_u128(1),
            name: "test".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: Vec::new(),
    }
}

fn empty_node() -> NodeData {
    NodeData {
        id: uuid::Uuid::from_u128(2),
        name: "test".into(),
        order: 0,
        parent: None,
        dimension: Some("general".into()),
        transform_3d: None,
        transform_2d: None,
        components: Default::default(),
        scripts: Default::default(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn assert_backend_error<T: Debug>(result: Result<T, PlayError>, expected: &str) {
    match result {
        Err(PlayError::Backend(message)) => assert_eq!(message, expected),
        Err(error) => panic!("expected backend capability error, got {error}"),
        Ok(value) => panic!("expected backend capability error, got {value:?}"),
    }
}

#[test]
fn default_backend_ui_snapshot_capability_is_empty() {
    let backend = DefaultOnlyBackend;

    assert!(backend.ui_canvas_snapshots().unwrap().is_empty());
}

#[test]
fn default_backend_runs_one_game_only() {
    assert!(DefaultOnlyBackend.new_instance().is_none());
}

#[test]
fn default_backend_has_no_process_whose_stderr_it_answers_with() {
    assert!(DefaultOnlyBackend.take_stderr_logs().is_empty());
}

#[test]
fn default_backend_optional_capabilities_report_specific_errors() {
    let mut backend = DefaultOnlyBackend;
    let world = empty_world();
    let node = empty_node();

    assert_backend_error(backend.input_state(), "this play backend does not expose input state");
    assert_backend_error(
        backend.send_command("Game", "command", "move"),
        "this play backend does not support command injection",
    );
    assert_backend_error(
        backend.send_input(PlayInput::Keys(vec!["Space".to_owned()])),
        "this play backend does not support input injection",
    );
    assert_backend_error(
        backend.render_frame(&world, Path::new("/project"), 640, 480, Path::new("/frame.png")),
        "this play backend does not support headless rendering",
    );
    assert_backend_error(
        backend.bake_nav_mesh(&[], &[], &NavBakeParams::default()),
        "this play backend does not support navmesh baking",
    );
    assert_backend_error(
        backend.apply_node(&node, &LiveNodeEdit::Active),
        "this play backend does not support live node edits",
    );
    assert_backend_error(
        backend.reload_scripts(Path::new("/project")),
        "this play backend does not support script reload",
    );
    let slots = SharedFrameSlots {
        descriptor: FrameDescriptor::new(1, 64, 32).unwrap(),
        memories: Vec::new(),
    };
    assert!(
        matches!(
            backend.share_frame_slots(slots),
            Err(PlayError::FramesNotShared(ref message)) if message == "this play backend does not take frame textures"
        ),
        "default share_frame_slots must reject frame sharing"
    );
    assert_backend_error(
        backend.set_run_mode(PlayRunMode::Running),
        "this play backend has no loop of its own",
    );
    assert_backend_error(backend.poll(None), "this play backend has no loop of its own");
    assert_eq!(backend.target_frame_rate(), None);
}

#[test]
fn summarize_rgba8_measures_uniform_and_patterned_luma() {
    assert_eq!(summarize_rgba8(&[1, 2, 3]), (false, 0.0));

    let (blue_non_blank, blue_luma) = summarize_rgba8(&[0, 0, 255, 255]);
    assert!(!blue_non_blank);
    assert!((blue_luma - 0.0722).abs() < 1e-4, "got {blue_luma}");

    let (white_non_blank, white_luma) = summarize_rgba8(&[255, 255, 255, 255, 255, 255, 255, 255]);
    assert!(!white_non_blank);
    assert!((white_luma - 1.0).abs() < 1e-5, "got {white_luma}");

    let (mixed_non_blank, mixed_luma) = summarize_rgba8(&[255, 0, 0, 255, 0, 255, 0, 255]);
    assert!(mixed_non_blank);
    assert!(
        (mixed_luma - ((0.2126 + 0.7152) / 2.0)).abs() < 1e-4,
        "got {mixed_luma}"
    );
}
