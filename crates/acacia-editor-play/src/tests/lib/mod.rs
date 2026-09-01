use std::{fmt::Debug, path::Path};

use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, NODE_FILE_FORMAT};

use super::*;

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
        assert_eq!(
            state.is_active(),
            expected.active,
            "{state:?} active capability"
        );
        assert_eq!(
            state.is_paused(),
            expected.paused,
            "{state:?} paused projection"
        );
        assert_eq!(
            state.can_enter(),
            expected.enterable,
            "{state:?} enter capability"
        );
        assert_eq!(
            state.can_stop(),
            expected.stoppable,
            "{state:?} stop capability"
        );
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
        assert_eq!(
            state.editor_mode_name(),
            expected.mode,
            "{state:?} editor mode"
        );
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

fn ui_node(tag: &str, id: Option<&str>) -> PlayUiNodeSnapshot {
    PlayUiNodeSnapshot {
        kind: PlayUiNodeKind::Element,
        tag: tag.to_owned(),
        id: id.map(str::to_owned),
        classes: Vec::new(),
        attributes: Vec::new(),
        text_content: None,
        children: Vec::new(),
        pseudo_state: PlayUiPseudoState::default(),
        scroll_offset: [0.0, 0.0],
    }
}

#[test]
fn document_lookup_returns_the_first_exact_identifier_match() {
    let document = PlayUiDocumentSnapshot {
        root: 0,
        nodes: vec![
            ui_node("anonymous", None),
            ui_node("first", Some("target")),
            ui_node("case-sensitive", Some("Target")),
            ui_node("duplicate", Some("target")),
        ],
    };

    assert_eq!(
        document.node_by_id("target").map(|node| node.tag.as_str()),
        Some("first")
    );
    assert_eq!(
        document.node_by_id("Target").map(|node| node.tag.as_str()),
        Some("case-sensitive")
    );
    assert!(document.node_by_id("missing").is_none());
    assert!(document.node_by_id("").is_none());
}

#[derive(Debug)]
struct DefaultOnlyBackend;

impl PlayModeBackend for DefaultOnlyBackend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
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
fn default_backend_optional_capabilities_report_specific_errors() {
    let mut backend = DefaultOnlyBackend;
    let world = empty_world();
    let node = empty_node();
    let keys = vec!["Space".to_owned()];
    let buttons = vec!["LeftButton".to_owned()];

    assert_backend_error(
        backend.input_state(),
        "this play backend does not expose input state",
    );
    assert_backend_error(
        backend.send_command("Game", "command", "move"),
        "this play backend does not support command injection",
    );
    assert_backend_error(
        backend.send_input(&keys),
        "this play backend does not support input injection",
    );
    assert_backend_error(
        backend.send_text("hello"),
        "this play backend does not support text input injection",
    );
    assert_backend_error(
        backend.send_pointer(12.0, 24.0, &buttons),
        "this play backend does not support pointer injection",
    );
    assert_backend_error(
        backend.render_frame(
            &world,
            Path::new("/project"),
            640,
            480,
            Path::new("/frame.png"),
        ),
        "this play backend does not support headless rendering",
    );
    assert_backend_error(
        backend.bake_navmesh(&[], &[], &NavBakeParams::default()),
        "this play backend does not support navmesh baking",
    );
    assert_backend_error(
        backend.apply_node(&node),
        "this play backend does not support live node edits",
    );
    assert_backend_error(
        backend.reload_scripts(Path::new("/project")),
        "this play backend does not support script reload",
    );
}
