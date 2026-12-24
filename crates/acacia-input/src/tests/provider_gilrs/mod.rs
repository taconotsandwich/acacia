use super::*;

#[test]
fn mapped_gilrs_controls_are_declared_with_matching_value_kinds() {
    let device = InputDeviceDescription {
        id: InputDeviceId(100),
        layout: "Gamepad".into(),
        name: "Gamepad".to_string(),
        platform_user: None,
        controls: gamepad_controls(),
    };
    let controls = device
        .controls
        .iter()
        .map(|control| (control.name.as_ref(), control.binding_kind))
        .collect::<std::collections::HashMap<_, _>>();

    for button in [
        gilrs::Button::South,
        gilrs::Button::East,
        gilrs::Button::North,
        gilrs::Button::West,
        gilrs::Button::LeftTrigger,
        gilrs::Button::RightTrigger,
        gilrs::Button::Select,
        gilrs::Button::Start,
        gilrs::Button::LeftThumb,
        gilrs::Button::RightThumb,
        gilrs::Button::DPadUp,
        gilrs::Button::DPadDown,
        gilrs::Button::DPadLeft,
        gilrs::Button::DPadRight,
        gilrs::Button::Mode,
    ] {
        let name = map_button(button).unwrap().strip_prefix("Gamepad/").unwrap();
        assert_eq!(controls.get(name), Some(&InputControlBindingKind::Button));
    }

    for axis in [
        gilrs::Axis::LeftStickX,
        gilrs::Axis::LeftStickY,
        gilrs::Axis::RightStickX,
        gilrs::Axis::RightStickY,
        gilrs::Axis::LeftZ,
        gilrs::Axis::RightZ,
        gilrs::Axis::DPadX,
        gilrs::Axis::DPadY,
    ] {
        let name = map_axis(axis).unwrap().strip_prefix("Gamepad/").unwrap();
        assert_eq!(controls.get(name), Some(&InputControlBindingKind::Axis));
    }

    #[cfg(feature = "action-maps")]
    {
        let mut controls = ControlPathInterner::new();
        let events = [
            ("Gamepad/South", InputValue::Bool(true)),
            ("Gamepad/LeftStickX", InputValue::Axis(0.5)),
            ("Gamepad/DpadX", InputValue::Axis(1.0)),
        ]
        .map(|(path, value)| RawInputEvent {
            device_id: InputDeviceId(100),
            control: ControlId(controls.intern(path)),
            value,
        });
        crate::provider_conformance::assert_events_match_descriptors(&[device], &events, &controls, None);
    }
}

#[test]
fn analog_triggers_do_not_emit_button_values_on_axis_controls() {
    assert_eq!(map_button(gilrs::Button::LeftTrigger2), None);
    assert_eq!(map_button(gilrs::Button::RightTrigger2), None);
}

#[test]
fn events_in_the_connect_poll_carry_the_new_pad() {
    let mut pads = Pads::<u32>::new();
    let mut events = Vec::new();
    let mut controls = ControlPathInterner::new();
    pads.map_poll(
        [
            (
                7,
                PadEvent::Connected {
                    name: "Pad".to_string(),
                    model: GamepadModel::Generic,
                },
            ),
            (7, PadEvent::Button(gilrs::Button::South, true)),
            (7, PadEvent::Axis(gilrs::Axis::LeftStickX, 0.5)),
            (9, PadEvent::Button(gilrs::Button::East, true)),
        ],
        &mut events,
        &mut controls,
    );

    let pad = pads.devices[0].id;
    let mapped: Vec<(InputDeviceId, &str)> = events
        .iter()
        .map(|event| (event.device_id, controls.resolve(event.control.0).unwrap()))
        .collect();
    assert_eq!(
        mapped,
        [(pad, "Gamepad/South"), (pad, "Gamepad/LeftStickX")],
        "a pad's first events carry its own handle, and a pad never connected maps nothing"
    );
}

#[test]
fn gamepad_model_uses_the_mapped_or_os_name() {
    for (name, os_name, model) in [
        ("Xbox Controller", "", GamepadModel::Xbox),
        ("DualSense Wireless Controller", "", GamepadModel::PlayStation),
        ("Switch Pro Controller", "", GamepadModel::Switch),
        (
            "Controller",
            "Sony Interactive Entertainment Wireless Controller",
            GamepadModel::PlayStation,
        ),
        ("Controller", "", GamepadModel::Generic),
    ] {
        assert_eq!(model_from_names(name, os_name), model);
    }
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Test pad".to_string(), GamepadModel::Switch);
    let device = pads.devices[0].id;
    assert_eq!(pads.models.get(&device), Some(&GamepadModel::Switch));
    pads.disconnect(1);
    assert!(!pads.models.contains_key(&device));
}

#[test]
fn trigger_button_changed_drives_the_trigger_axis() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Test pad".to_string(), GamepadModel::Generic);
    let mut events = Vec::new();
    let mut controls = ControlPathInterner::new();
    for (button, path) in [
        (gilrs::Button::LeftTrigger2, "Gamepad/LeftTrigger"),
        (gilrs::Button::RightTrigger2, "Gamepad/RightTrigger"),
    ] {
        for value in [0.25, 0.75, 0.0] {
            let mapped = button_changed(button, value).map(|event| (1, event));
            pads.map_poll(mapped, &mut events, &mut controls);
            let event = events.last().expect("a trigger value emits an axis event");
            assert_eq!(controls.resolve(event.control.0), Some(path));
            assert_eq!(event.device_id, pads.devices[0].id);
            assert_eq!(event.value, InputValue::Axis(value));
        }
    }
    assert!(button_changed(gilrs::Button::South, 0.5).is_none());
}

#[cfg(feature = "action-maps")]
#[test]
fn builtin_pad_is_a_gamepad_layout_device() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "Pad".to_string(), GamepadModel::Generic);
    let pad = &pads.devices[0];
    let layouts = crate::layouts::builtin_layouts();
    let layout = layouts.get(&pad.layout).expect("the pad names a built-in layout");

    assert!(layout.is("Gamepad"));
    assert_eq!(layout.declaration_errors(pad), Vec::<String>::new());
}

#[test]
fn playstation_pad_names_south_cross() {
    let mut pads = Pads::<u32>::new();
    pads.connect(1, "DualSense".to_string(), GamepadModel::PlayStation);
    pads.connect(2, "Xbox".to_string(), GamepadModel::Xbox);
    pads.connect(3, "Pad".to_string(), GamepadModel::Generic);
    let [playstation, xbox, generic] = [0, 1, 2].map(|index| pads.devices[index].id);

    assert_eq!(pads.label(playstation, "Gamepad/South"), Some("Cross"));
    assert_eq!(pads.label(playstation, "Gamepad/East"), Some("Circle"));
    assert_eq!(pads.label(xbox, "Gamepad/South"), Some("A"));
    assert_eq!(pads.label(generic, "Gamepad/South"), None);
    assert_eq!(pads.label(playstation, "Gamepad/LeftStickX"), None);
    assert_eq!(pads.label(playstation, "Keyboard/KeyS"), None);
}

#[test]
fn a_provider_without_haptics_runs_no_force_feedback_worker() {
    let mut provider = GilrsProvider::without_haptics().expect("gilrs initializes without connected gamepads");

    let effect = gilrs::ff::EffectBuilder::new().finish(provider.gilrs.get_mut().unwrap());

    assert!(effect.is_err(), "a provider that moves no motor took an effect");
}

#[test]
fn polling_removes_orphaned_effects_and_keeps_registered_pads_effects() {
    let mut provider = GilrsProvider::new().expect("gilrs initializes without connected gamepads");
    let orphan = InputDeviceId(u32::MAX);
    let registered = InputDeviceId(u32::MAX - 1);
    for device in [orphan, registered] {
        let effect = gilrs::ff::EffectBuilder::new()
            .finish(provider.gilrs.get_mut().unwrap())
            .expect("an effect with no attached devices needs no force-feedback hardware");
        provider.effects.insert(device, effect);
    }
    provider.pads.models.insert(registered, GamepadModel::Generic);

    provider.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());

    assert!(!provider.effects.contains_key(&orphan));
    assert!(provider.effects.contains_key(&registered));
    assert_eq!(provider.effects.len(), 1);
    provider.stop_haptics(registered);
    assert!(provider.effects.is_empty());
}
