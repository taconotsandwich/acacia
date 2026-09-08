use super::*;

mod backend_contract_suite;
mod backend_equivalence;
mod ipc;
mod ipc_backend;
mod play_child;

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
