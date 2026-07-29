use acacia_input::{
    config::InputConfig, ActionId, ActionPhase, InputContextDescriptor, InputResource,
};

const ACTION_CONFIG: &str = r#"
[input]
log_capacity = 32

[input.maps.Gameplay.actions.Jump]
type = "Button"

[[input.maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"

[input.maps.Gameplay.actions.Unrelated]
type = "Button"

[[input.maps.Gameplay.actions.Unrelated.bindings]]
path = "Keyboard/Enter"
"#;

#[derive(Debug, PartialEq, Eq)]
struct ActionProjection {
    phase: ActionPhase,
    actuated: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct FrameProjection {
    frame: u64,
    jump: ActionProjection,
    unrelated: ActionProjection,
    emitted: Vec<(ActionId, ActionPhase, bool, u64)>,
}

#[test]
fn space_to_jump_has_exact_neutral_press_held_release_frame_projection() {
    let config = InputConfig::from_toml(ACTION_CONFIG).expect("reviewed input map must parse");
    let mut input =
        InputResource::with_config(&config).expect("reviewed input map must build publicly");
    input.context_stack.push(InputContextDescriptor {
        name: "Gameplay".to_owned(),
        priority: 0,
        maps: vec!["Gameplay".to_owned()],
        consume_all: false,
        modal: false,
    });
    let jump = action_id(&input, "Gameplay/Jump");
    let unrelated = action_id(&input, "Gameplay/Unrelated");

    let actual = vec![
        drive_and_project(&mut input, &[], jump, unrelated),
        drive_and_project(&mut input, &["Space"], jump, unrelated),
        drive_and_project(&mut input, &["Space"], jump, unrelated),
        drive_and_project(&mut input, &[], jump, unrelated),
        drive_and_project(&mut input, &[], jump, unrelated),
    ];
    let expected = vec![
        projection(1, ActionPhase::Waiting, false, jump, None),
        projection(
            2,
            ActionPhase::Started,
            true,
            jump,
            Some(ActionPhase::Started),
        ),
        projection(
            3,
            ActionPhase::Performed,
            true,
            jump,
            Some(ActionPhase::Performed),
        ),
        projection(
            4,
            ActionPhase::Canceled,
            false,
            jump,
            Some(ActionPhase::Canceled),
        ),
        projection(5, ActionPhase::Waiting, false, jump, None),
    ];

    assert_eq!(
        actual, expected,
        "Space must route only to Jump on the reviewed neutral/press/held/release frames"
    );
}

fn action_id(input: &InputResource, path: &str) -> ActionId {
    ActionId(
        input
            .interner
            .lookup(path)
            .unwrap_or_else(|| panic!("reviewed action `{path}` must be interned")),
    )
}

fn drive_and_project(
    input: &mut InputResource,
    held: &[&str],
    jump: ActionId,
    unrelated: ActionId,
) -> FrameProjection {
    input.drive_keyboard_held(held);
    input.resolve_current_raw_state();
    let snapshot = input
        .last_snapshot()
        .expect("every resolved input frame must publish a snapshot");
    let emitted = input
        .pending_action_events
        .iter()
        .map(|event| {
            (
                event.action_id,
                event.phase,
                event.value.as_bool(),
                event.frame,
            )
        })
        .collect();
    FrameProjection {
        frame: snapshot.frame,
        jump: snapshot_action(snapshot, jump),
        unrelated: snapshot_action(snapshot, unrelated),
        emitted,
    }
}

fn snapshot_action(
    snapshot: &acacia_input::snapshot::FrameInput,
    action: ActionId,
) -> ActionProjection {
    let state = snapshot
        .actions
        .iter()
        .find(|state| state.action_id == action)
        .unwrap_or_else(|| panic!("snapshot must contain action {}", action.0));
    ActionProjection {
        phase: state.phase,
        actuated: state.value.as_bool(),
    }
}

fn projection(
    frame: u64,
    jump_phase: ActionPhase,
    jump_actuated: bool,
    jump: ActionId,
    emitted_phase: Option<ActionPhase>,
) -> FrameProjection {
    let emitted = emitted_phase
        .map(|phase| vec![(jump, phase, jump_actuated, frame)])
        .unwrap_or_default();
    FrameProjection {
        frame,
        jump: ActionProjection {
            phase: jump_phase,
            actuated: jump_actuated,
        },
        unrelated: ActionProjection {
            phase: ActionPhase::Waiting,
            actuated: false,
        },
        emitted,
    }
}
