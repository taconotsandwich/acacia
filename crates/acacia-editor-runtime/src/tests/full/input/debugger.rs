use super::*;

fn jump_backend() -> RuntimePlayBackend {
    let mut backend = input_backend();
    backend.step(1).unwrap();
    {
        let input = backend
            .session
            .as_mut()
            .unwrap()
            .app
            .world
            .resource_mut::<InputResource>();
        let primary = input.primary_user();
        input.pair(primary, DeviceId(u32::MAX)).unwrap();
        input.action_maps = acacia_input::config::InputConfig::from_asset_toml(
            r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
        )
        .unwrap()
        .build(&mut input.interner)
        .unwrap()
        .0;
    }
    backend
}

#[test]
fn input_debugger_shows_a_held_action_and_its_paired_device() {
    let mut backend = jump_backend();
    backend
        .send_input(PlayInput::Keys(vec!["Space".into()]))
        .unwrap();
    backend.step(1).unwrap();
    let state = backend.input_state().unwrap();
    let keyboard = state
        .devices
        .iter()
        .find(|device| device.kind == "Keyboard")
        .unwrap();
    assert_eq!(keyboard.id, u32::MAX);
    assert_eq!(state.users[0].devices, vec![keyboard.id]);
    let jump = state
        .actions
        .iter()
        .find(|action| action.action == "Jump")
        .unwrap();
    assert_eq!(jump.user, 0);
    assert_eq!(jump.map, "Gameplay");
    assert_eq!(jump.phase, "Performed");
    assert_eq!(jump.value, "Bool(true)");
    backend.exit().unwrap();
}

#[test]
fn event_trace_lists_started_performed_and_canceled_in_order() {
    use acacia_editor_play::{PlayInputMirror, PlayInputQuery};
    let mut backend = jump_backend();
    let mut mirror = PlayInputMirror::default();
    backend
        .send_input(PlayInput::Keys(vec!["Space".into()]))
        .unwrap();
    backend.step(1).unwrap();
    let diff = backend
        .input_state_since(PlayInputQuery {
            trace: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        diff.trace
            .iter()
            .map(|event| event.phase.as_str())
            .collect::<Vec<_>>(),
        ["Started", "Performed"]
    );
    assert!(
        diff.trace
            .iter()
            .all(|event| event.device == Some(u32::MAX))
    );
    mirror.apply(diff);
    backend.step(1).unwrap();
    let diff = backend
        .input_state_since(PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        })
        .unwrap();
    assert!(
        diff.trace.is_empty(),
        "held Actuated callbacks are not logged"
    );
    mirror.apply(diff);
    backend.send_input(PlayInput::Keys(Vec::new())).unwrap();
    backend.step(1).unwrap();
    let diff = backend
        .input_state_since(PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        })
        .unwrap();
    assert_eq!(diff.trace.len(), 1);
    assert_eq!(diff.trace[0].phase, "Canceled");
    assert_eq!(diff.trace[0].device, Some(u32::MAX));
    mirror.apply(diff);
    let events = &mirror.state().trace;
    assert_eq!(events.len(), 3);
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0].sequence < pair[1].sequence
                && pair[0].timestamp <= pair[1].timestamp)
    );
    let diff = backend
        .input_state_since(PlayInputQuery {
            trace: true,
            since: mirror.revision(),
        })
        .unwrap();
    assert!(
        diff.trace.is_empty(),
        "inspection does not duplicate retained events"
    );
    backend.exit().unwrap();
}
