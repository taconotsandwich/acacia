use super::*;

#[test]
fn mapped_gilrs_controls_are_declared_with_matching_value_kinds() {
    let device = DeviceInfo {
        id: DeviceId(100),
        device_type: "Gamepad",
        name: "Gamepad".to_string(),
        controls: gamepad_controls(),
    };
    let controls = device
        .controls
        .iter()
        .map(|control| (control.name, control.binding_kind))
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
        let name = map_button(button).unwrap();
        assert_eq!(controls.get(name), Some(&ControlBindingKind::Button));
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
        let name = map_axis(axis).unwrap();
        assert_eq!(controls.get(name), Some(&ControlBindingKind::Axis));
    }

    crate::provider_conformance::assert_events_match_descriptors(
        &[device],
        &[
            RawInputEvent {
                device_id: DeviceId(100),
                control_path: "Gamepad/South".to_string(),
                value: ActionValue::Bool(true),
            },
            RawInputEvent {
                device_id: DeviceId(100),
                control_path: "Gamepad/LeftStickX".to_string(),
                value: ActionValue::Axis(0.5),
            },
            RawInputEvent {
                device_id: DeviceId(100),
                control_path: "Gamepad/DpadX".to_string(),
                value: ActionValue::Axis(1.0),
            },
        ],
        None,
    );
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
    pads.map_poll(
        [
            (
                7,
                PadEvent::Connected {
                    name: "Pad".to_string(),
                },
            ),
            (7, PadEvent::Button(gilrs::Button::South, true)),
            (7, PadEvent::Axis(gilrs::Axis::LeftStickX, 0.5)),
            (9, PadEvent::Button(gilrs::Button::East, true)),
        ],
        &mut events,
    );

    let pad = pads.devices[0].id;
    let mapped: Vec<(DeviceId, &str)> = events
        .iter()
        .map(|event| (event.device_id, event.control_path.as_str()))
        .collect();
    assert_eq!(
        mapped,
        [(pad, "Gamepad/South"), (pad, "Gamepad/LeftStickX")],
        "a pad's first events carry its own handle, and a pad never connected maps nothing"
    );
}
