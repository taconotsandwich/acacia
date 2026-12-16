#[test]
fn poll_tick_rejects_unregistered_custom_provider_payload() {
    let mut res = InputResource::new();
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = crate::types::custom_value_schema_hash(
        "HandJoint",
        [
            ("B0", "bool"),
            ("B1", "bool"),
            ("B2", "bool"),
            ("B3", "bool"),
        ],
    );
    let mut provider = custom_fixture_provider();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: InputValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick(1.0 / 60.0)
        .expect("a malformed event is skipped, not a failed poll");
    assert_eq!(
        res.rejected_events,
        vec![InputPollError::UnregisteredCustomValue {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".into(),
            },
            type_id,
        }]
    );
    let joint = res.interner.lookup("XRController/Left/Joint").unwrap();
    assert_eq!(res.raw_state.generic(crate::control_path::ControlId(joint)), None);
}

#[test]
fn poll_tick_accepts_registered_custom_provider_payload() {
    let mut res = InputResource::new();
    register_four_byte_schema(&mut res, "HandJoint");
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = custom_fixture_provider();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: InputValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick(1.0 / 60.0)
        .expect("registered custom input should poll");

    let id = res.interner.lookup("XRController/Left/Joint").unwrap();
    assert_eq!(
        res.raw_state.generic(crate::control_path::ControlId(id)),
        Some(InputValue::custom(type_id, schema_hash, [1, 2, 3, 4]))
    );
}

#[test]
fn poll_tick_uses_presence_actuation_for_zero_byte_custom_payload() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[valueTypes.Marker]
actuation = "presence"

[maps.XR.actions.Marker]
type = "PassThrough"
value = "Marker"

[[maps.XR.actions.Marker.bindings]]
path = "XRController/Left/Marker"
"#,
    )
    .unwrap();
    let mut res = crate::tests::resource_from_asset(&config).unwrap();
    res.primary_mut()
        .context_stack
        .push(crate::context::InputContextDescriptor {
            name: "XR".to_string(),
            priority: 0,
            map: "XR".to_string(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    let action_id = res.action_maps.action_id("XR/Marker").unwrap();
    let type_id = crate::types::custom_value_type_id("Marker");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = custom_fixture_provider();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Marker".into(),
        value: InputValue::custom(type_id, schema_hash, []),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick(1.0 / 60.0)
        .expect("valid presence custom input should poll");

    let evt = res
        .primary()
        .pending_action_events
        .iter()
        .find(|event| event.action_id == action_id)
        .expect("presence marker should emit a pass-through event");
    assert_eq!(evt.phase, ActionPhase::Performed);
    assert!(evt.value.as_bool());
}

#[test]
fn poll_tick_rejects_wrong_schema_hash_custom_provider_payload() {
    let mut res = InputResource::new();
    register_four_byte_schema(&mut res, "HandJoint");
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let expected_schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = custom_fixture_provider();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: InputValue::custom(type_id, 12345, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    let expected_devices: Vec<_> = res
        .providers
        .devices()
        .iter()
        .map(|device| (device.id, device.name.clone(), device.layout.as_ref().to_owned()))
        .collect();
    let frame_before = res.frame;

    res.poll_tick(1.0 / 60.0)
        .expect("a malformed event is skipped, not a failed poll");
    assert_eq!(res.frame, frame_before + 1);
    let actual_devices: Vec<_> = res
        .providers
        .devices()
        .iter()
        .map(|device| (device.id, device.name.clone(), device.layout.as_ref().to_owned()))
        .collect();
    assert_eq!(actual_devices, expected_devices);
    assert!(res.primary().pending_action_events.is_empty());
    assert_eq!(
        res.rejected_events,
        vec![InputPollError::CustomValueSchemaHashMismatch {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".into(),
            },
            value_type: "HandJoint".to_string(),
            type_id,
            expected: expected_schema_hash,
            actual: 12345,
        }]
    );
    let joint = res.interner.lookup("XRController/Left/Joint").unwrap();
    assert_eq!(res.raw_state.generic(crate::control_path::ControlId(joint)), None);
}

#[test]
fn poll_tick_rejects_wrong_sized_injected_custom_action() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[valueTypes.HandJoint]
fields = [
  { name = "B0", type = "Button" },
  { name = "B1", type = "Button" },
  { name = "B2", type = "Button" },
  { name = "B3", type = "Button" },
]

[maps.Test.actions.Hand]
type = "PassThrough"
value = "HandJoint"
"#,
    )
    .unwrap();
    let mut res = crate::tests::resource_from_asset(&config).unwrap();
    let action_id = res.action_maps.action_id("Test/Hand").unwrap();
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    res.primary_mut().inject_frame_input(FrameInput {
        delta_actions: Vec::new(),
        actuated: Vec::new(),
        frame: 1,
        timestamp: 0.1,
        actions: vec![crate::snapshot::FrameActionState {
            action_id,
            phase: ActionPhase::Performed,
            value: InputValue::custom(type_id, schema_hash, [1, 2, 3]),
        }],
    });

    let error = res
        .poll_tick(1.0 / 60.0)
        .expect_err("wrong custom payload size must be rejected");
    assert_eq!(
        error,
        InputPollError::CustomValuePayloadSizeMismatch {
            location: InputValueLocation::InjectedAction { action_id },
            value_type: "HandJoint".to_string(),
            type_id,
            expected: 4,
            actual: 3,
        }
    );
    assert_eq!(
        res.primary().intent_log.current_value(action_id),
        InputValue::None
    );
    assert_eq!((res.frame, res.primary().snapshot_history.len()), (0, 0));
    assert!(res.primary().injected_frame.is_some());
}

#[test]
fn inject_frame_input_sets_injected_field() {
    let mut res = InputResource::new();
    let fi = crate::snapshot::FrameInput {
        delta_actions: Vec::new(),
        actuated: Vec::new(),
        frame: 5,
        timestamp: 1.0,
        actions: vec![],
    };
    res.primary_mut().inject_frame_input(fi.clone());
    assert!(res.primary().injected_frame.is_some());
    let stored = res.primary().injected_frame.as_ref().unwrap();
    assert_eq!(stored.frame, fi.frame);
}

#[test]
fn snapshot_history_starts_empty() {
    let res = InputResource::new();
    assert!(res.primary().snapshot_history.is_empty());
    assert!(res.primary().last_snapshot().is_none());
}

#[test]
fn snapshot_history_caps_at_capacity() {
    let mut res = InputResource::new();
    for i in 0..70u64 {
        res.primary_mut().push_snapshot(FrameInput {
            delta_actions: Vec::new(),
            actuated: Vec::new(),
            frame: i,
            timestamp: i as f64,
            actions: vec![],
        });
    }
    assert_eq!(
        res.primary().snapshot_history.len(),
        crate::users::SNAPSHOT_HISTORY_CAPACITY
    );
    assert_eq!(res.primary().last_snapshot().unwrap().frame, 69);
}

#[test]
fn pushing_the_same_map_twice_resolves_each_binding_once() {
    let mut input = button_resource("Keyboard/Space", "");
    let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
    map.actions.get_mut("Click").unwrap().action_type = crate::ActionType::PassThrough;
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Second".into(),
            priority: 10,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Bool(true))],
    );
    assert_eq!(button_phases(&input), vec![ActionPhase::Performed]);
    poll_button_events(&mut input, vec![]);
    assert!(button_phases(&input).is_empty());
    assert_eq!(input.primary().last_snapshot().unwrap().actuated.len(), 1);
}
