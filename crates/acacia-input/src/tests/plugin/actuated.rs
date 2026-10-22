fn actuated_count(input: &InputResource) -> usize {
    serde_json::to_value(input.last_snapshot().unwrap())
        .unwrap()
        .get("actuated")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len)
}

#[test]
fn actuated_reports_every_held_frame_after_the_phase_events() {
    let mut input = button_resource("Keyboard/Space", "");
    let action = input.action_maps.maps["Gameplay"].actions["Click"].action_id;
    for frame in 0..3 {
        poll_button_events(
            &mut input,
            if frame == 0 {
                vec![make_event("Keyboard/Space", ActionValue::Bool(true))]
            } else {
                vec![]
            },
        );
        assert_eq!(actuated_count(&input), 1, "held frame {frame}");
        let phases = &input.last_snapshot().unwrap().actions;
        assert_eq!(phases.len(), if frame == 0 { 2 } else { 0 });
        assert_eq!(
            input
                .intent_log
                .read_history(action, input.time, 10.0)
                .len(),
            2
        );
    }
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", ActionValue::Bool(false))],
    );
    assert_eq!(actuated_count(&input), 0);
}

#[test]
fn one_frame_tap_has_no_actuated() {
    let mut input = button_resource("Keyboard/Space", "");
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Space", ActionValue::Bool(true)),
            make_event("Keyboard/Space", ActionValue::Bool(false)),
        ],
    );
    assert_eq!(actuated_count(&input), 0);
    assert_eq!(input.last_snapshot().unwrap().actions.len(), 3);
}

#[test]
fn actuated_hold_keeps_the_current_started_phase() {
    let mut input = button_resource("Keyboard/Space", r#"interaction = "Hold(0.5)""#);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );
    let snapshot = serde_json::to_value(input.last_snapshot().unwrap()).unwrap();
    let held = snapshot
        .get("actuated")
        .and_then(serde_json::Value::as_array)
        .expect("Actuated list");
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["phase"], "Started");
    let action = input.action_maps.maps["Gameplay"].actions["Click"].action_id;
    assert!(!input
        .intent_log
        .was_performed_within(action, input.time, 10.0));
}

#[test]
fn phase_snapshots_preserve_time_order_across_actions() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.maps.Gameplay.actions.First]
type = "Button"
[[input.maps.Gameplay.actions.First.bindings]]
path = "Keyboard/Space"
[input.maps.Gameplay.actions.Second]
type = "Button"
[[input.maps.Gameplay.actions.Second.bindings]]
path = "Keyboard/Enter"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Space", ActionValue::Bool(true)),
            make_event("Keyboard/Enter", ActionValue::Bool(true)),
            make_event("Keyboard/Space", ActionValue::Bool(false)),
            make_event("Keyboard/Enter", ActionValue::Bool(false)),
        ],
    );
    assert_eq!(input.pending_action_events.len(), 6);
    let events = input
        .pending_action_events
        .iter()
        .map(|event| (event.action_id, event.phase))
        .collect::<Vec<_>>();
    let states = input
        .last_snapshot()
        .unwrap()
        .actions
        .iter()
        .map(|state| (state.action_id, state.phase))
        .collect::<Vec<_>>();
    assert_eq!(states, events);
}

#[test]
fn passthrough_performs_only_when_its_value_changes_including_zero() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.maps.Gameplay.actions.Look]
type = "PassThrough"
[[input.maps.Gameplay.actions.Look.bindings]]
path = "Gamepad/LeftStickX"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    for (value, expected) in [
        (Some(0.75), Some(0.75)),
        (None, None),
        (Some(0.25), Some(0.25)),
        (Some(0.0), Some(0.0)),
        (None, None),
    ] {
        poll_button_events(
            &mut input,
            value
                .into_iter()
                .map(|value| make_event("Gamepad/LeftStickX", ActionValue::Axis(value)))
                .collect(),
        );
        let actual = input
            .pending_action_events
            .iter()
            .map(|event| {
                assert_eq!(event.phase, ActionPhase::Performed);
                event.value.as_f32()
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn passthrough_keeps_all_subframe_value_changes() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.maps.Gameplay.actions.Look]
type = "PassThrough"
[[input.maps.Gameplay.actions.Look.bindings]]
path = "Gamepad/LeftStickX"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    poll_button_events(
        &mut input,
        [0.75, 0.25, 0.0]
            .into_iter()
            .map(|value| make_event("Gamepad/LeftStickX", ActionValue::Axis(value)))
            .collect(),
    );
    assert_eq!(
        input
            .pending_action_events
            .iter()
            .map(|event| event.value.as_f32())
            .collect::<Vec<_>>(),
        vec![0.75, 0.25, 0.0]
    );
    assert_eq!(actuated_count(&input), 0);
}

#[test]
fn passthrough_reports_custom_value_changes_without_actuation() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input]
[valueTypes.Marker]
actuation = "none"
fields = [{ name = "X", type = "Axis" }]
[input.maps.Gameplay.actions.Marker]
type = "PassThrough"
value = "Marker"
[[input.maps.Gameplay.actions.Marker.bindings]]
path = "XRController/Marker"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    let type_id = crate::custom_value_type_id("Marker");
    let schema = input.action_maps.custom_value_schema_hash(type_id);
    for (value, count) in [(1.0_f32, 1), (2.0, 1), (2.0, 0)] {
        poll_button_events(
            &mut input,
            vec![make_event(
                "XRController/Marker",
                ActionValue::custom(type_id, schema, value.to_le_bytes()),
            )],
        );
        assert_eq!(input.pending_action_events.len(), count);
        assert_eq!(actuated_count(&input), 0);
        if count == 1 {
            let frame = input.last_snapshot().unwrap();
            let action = input.action_maps.maps["Gameplay"].actions["Marker"].action_id;
            let mut restored = crate::intent_log::IntentLog::new(16);
            crate::snapshot::inject(frame, &mut restored);
            assert_eq!(
                restored.current_value(action),
                input.intent_log.current_value(action)
            );
            assert!(!restored.is_pressed(action));
        }
    }
    let action = input.action_maps.maps["Gameplay"].actions["Marker"].action_id;
    let old_value = input.intent_log.current_value(action);
    let context = input.context_stack.iter().next().unwrap().id;
    input.context_stack.pop(context).unwrap();
    poll_button_events(&mut input, vec![]);
    assert!(input.pending_action_events.is_empty());
    assert_ne!(input.intent_log.current_value(action), old_value);
    input
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    poll_button_events(&mut input, vec![]);
    assert_eq!(input.pending_action_events.len(), 1);
}

#[test]
fn passthrough_hold_to_tap_does_not_bypass_accessibility() {
    let mut input = button_resource("Keyboard/Space", "");
    let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
    let action = map.actions.get_mut("Click").unwrap();
    action.action_type = crate::ActionType::PassThrough;
    input
        .accessibility
        .set_mode(action.action_id, crate::AccessibilityMode::HoldToTap);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );
    assert!(input.pending_action_events.is_empty());
    assert_eq!(actuated_count(&input), 0);
}

#[test]
fn injected_inactive_actuation_is_normalized_away() {
    let mut input = button_resource("Keyboard/Space", "");
    let action = input.action_maps.maps["Gameplay"].actions["Click"].action_id;
    let state = crate::FrameActionState {
        action_id: action,
        phase: ActionPhase::Performed,
        value: ActionValue::Bool(false),
    };
    let frame = serde_json::from_value(serde_json::json!({
        "frame": 1, "timestamp": 0.125, "actions": [], "actuated": [state],
    }))
    .unwrap();
    input.inject_frame_input(frame);
    input.poll_tick(0.125).unwrap();
    assert_eq!(actuated_count(&input), 0);
    assert!(!input.intent_log.is_pressed(action));
}
