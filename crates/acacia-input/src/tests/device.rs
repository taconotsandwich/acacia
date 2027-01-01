use super::*;
use crate::device_control::{InputControlPath, InputUsage, InputUsages};
use crate::engine::InputState;
use crate::gamepad::{GamepadAxis, GamepadButton, GamepadDevice};
use crate::mouse::{Mouse, MouseButton};
use crate::provider::{ControlInfo, MockProvider, QueuedInputEvent};
use crate::touchscreen::Touchscreen;
use crate::types::{GamepadStick, InputControlBindingKind, InputValue};
use acacia_core::Vector2;

const KEYBOARD: InputDeviceId = InputDeviceId(0);
const MOUSE: InputDeviceId = InputDeviceId(1);
const PAD: InputDeviceId = InputDeviceId(11);
const ODD: InputDeviceId = InputDeviceId(20);

fn provider(events: &[(InputDeviceId, &str, InputValue)]) -> MockProvider {
    let mut devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    devices.push(InputDeviceDescription {
        id: PAD,
        layout: "Gamepad".into(),
        name: "Pad".into(),
        platform_user: PlatformUserId::new(9),
        controls: vec![
            ControlInfo::new("South", InputControlBindingKind::Button),
            ControlInfo::new("LeftTrigger", InputControlBindingKind::Axis),
        ],
    });
    devices.push(InputDeviceDescription {
        id: ODD,
        layout: "NoSuchLayout".into(),
        name: "Odd".into(),
        platform_user: None,
        controls: Vec::new(),
    });
    let mut provider = MockProvider::with_devices(devices);
    for (device, path, value) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: *device,
            control_path: (*path).to_owned().into(),
            value: value.clone(),
        });
    }
    provider
}

fn input_after(frames: &[&[(InputDeviceId, &str, InputValue)]]) -> Input {
    let mut state = InputState::new();
    for events in frames {
        state.set_provider(Box::new(provider(events)));
        state.poll_tick(0.25).unwrap();
    }
    state.into_input()
}

fn device(input: &Input, id: InputDeviceId) -> InputDevice {
    input.devices().into_iter().find(|device| device.id() == id).unwrap()
}

#[test]
fn devices_list_every_provider_device_with_its_layout_and_frame_time() {
    let input = input_after(&[&[]]);
    let devices = input.devices();
    assert_eq!(
        devices.iter().map(InputDevice::id).collect::<Vec<_>>(),
        [KEYBOARD, MOUSE, PAD, ODD]
    );
    let pad = device(&input, PAD);
    assert_eq!(pad.name(), "Pad");
    assert_eq!(pad.layout(), &InputLayouts::GAMEPAD);
    assert_eq!(pad.platform_user(), PlatformUserId::new(9));
    assert!(pad.is(&input, &InputLayouts::GAMEPAD));
    assert!(!pad.is(&input, &InputLayouts::KEYBOARD));
    assert!(pad.is_connected(&input));
    assert_eq!(input.frame_time(), std::time::Duration::from_millis(250));
}

#[test]
fn a_device_of_an_undeclared_layout_has_the_invalid_layout_and_no_controls() {
    let input = input_after(&[&[]]);
    let odd = device(&input, ODD);
    assert!(!odd.layout().is_valid());
    assert_eq!(odd.layout().name(), "");
    assert!(!odd.is_connected(&input));
    assert!(odd.controls(&input).is_empty());
    assert!(!odd.is(&input, &InputLayouts::GAMEPAD));
    assert_ne!(odd, device(&input, PAD));
}

#[test]
fn layouts_name_their_base() {
    let input = input_after(&[&[]]);
    assert!(InputLayouts::TOUCHSCREEN.is_valid());
    assert!(InputLayouts::KEYBOARD.is(&input, &InputLayouts::KEYBOARD));
    assert!(!InputLayouts::KEYBOARD.base(&input).is_valid());
    assert!(!InputDeviceLayout::default().is(&input, &InputDeviceLayout::default()));
}

#[test]
fn a_device_lists_its_controls_with_their_paths_and_values() {
    let input = input_after(&[&[(PAD, "Gamepad/LeftTrigger", InputValue::Axis(0.5))]]);
    let pad = device(&input, PAD);
    let controls = pad.controls(&input);
    assert_eq!(
        controls
            .iter()
            .map(|control| control.path().to_string())
            .collect::<Vec<_>>(),
        ["Gamepad/South", "Gamepad/LeftTrigger"]
    );
    let trigger = &controls[1];
    assert_eq!(trigger.name(), "LeftTrigger");
    assert_eq!(trigger.device(), &pad);
    assert!(trigger.is_rebindable());
    assert_eq!(trigger.custom_type_id(), 0);
    assert_eq!(trigger.custom_schema_hash(), 0);
    assert_eq!(trigger.value(&input), InputValue::Axis(0.5));
    assert!(trigger.is_actuated(&input));
    assert_eq!(trigger.started_this_frame(&input), None);
    let south = &controls[0];
    assert_eq!(south.value(&input), InputValue::Bool(false));
    assert_eq!(south.started_this_frame(&input), Some(false));
    assert_eq!(
        south.usages(&input).iter().map(InputUsage::name).collect::<Vec<_>>(),
        ["Submit"]
    );
    assert_eq!(pad.display_name(&input, south.path()), "South");
    assert_eq!(pad.display_name(&input, &InputControlPath::NONE), "");
    assert_eq!(pad.glyph(&input, south.path()), None);
}

#[test]
fn control_paths_parse_only_declared_controls() {
    let input = input_after(&[&[]]);
    let space = InputControlPath::parse(&input, "Keyboard/Space").unwrap();
    assert_eq!(space, InputControlPath::of_key(crate::Key::Space));
    assert_eq!(space.layout(), InputLayouts::KEYBOARD);
    assert_eq!(space.control_name(), "Space");
    assert!(InputControlPath::parse(&input, "Keyboard/NoSuchKey").is_none());
    assert!(InputControlPath::NONE.is_none());
    assert!(!InputControlPath::NONE.layout().is_valid());
    assert_eq!(
        InputControlPath::of_mouse_button(MouseButton::Back).to_string(),
        "Mouse/Button4"
    );
    assert_eq!(
        InputControlPath::of_gamepad_stick(GamepadStick::Right).to_string(),
        "Gamepad/RightStick"
    );
    for path in [
        InputControlPath::of_gamepad_button(GamepadButton::Guide),
        InputControlPath::of_gamepad_axis(GamepadAxis::DpadY),
        InputControlPath::MOUSE_POSITION,
        InputControlPath::MOUSE_DELTA,
        InputControlPath::MOUSE_SCROLL,
    ] {
        assert_eq!(InputControlPath::parse(&input, &path.to_string()), Some(path));
    }
    assert_eq!(InputUsage::parse(&input, "Cancel"), Some(InputUsages::CANCEL));
    assert_eq!(InputUsage::parse(&input, "NoSuchUsage"), None);
    assert!(InputUsage::NONE.is_none());
}

#[test]
fn the_mouse_reads_its_buttons_and_pointer() {
    let input = input_after(&[
        &[(MOUSE, "Mouse/Position", InputValue::Vector2(Vector2::new(3.0, 4.0)))],
        &[(MOUSE, "Mouse/LeftButton", InputValue::Bool(true))],
    ]);
    let mouse = Mouse::current(&input);
    assert!(mouse.is_available());
    assert_eq!(mouse.device().map(|device| device.id()), Some(MOUSE));
    assert!(mouse.started_this_frame(MouseButton::Left));
    assert!(mouse.is_pressed(MouseButton::Left));
    assert!(!mouse.canceled_this_frame(MouseButton::Left));
    assert!(!mouse.is_pressed(MouseButton::Right));
    assert_eq!(mouse.position(), Vector2::new(3.0, 4.0));
    assert_eq!(mouse.scroll_delta(), Vector2::ZERO);
}

#[test]
fn a_gamepad_reads_its_buttons_axes_and_sticks() {
    let input = input_after(&[&[
        (PAD, "Gamepad/South", InputValue::Bool(true)),
        (PAD, "Gamepad/LeftTrigger", InputValue::Axis(0.75)),
    ]]);
    assert!(GamepadDevice::of(&input, &device(&input, KEYBOARD)).is_none());
    let pad = GamepadDevice::of(&input, &device(&input, PAD)).unwrap();
    assert_eq!(pad.name(), "Pad");
    assert!(pad.is_connected());
    assert!(pad.started_this_frame(GamepadButton::South));
    assert!(pad.is_pressed(GamepadButton::South));
    assert!(!pad.canceled_this_frame(GamepadButton::South));
    assert!(!pad.is_pressed(GamepadButton::East));
    assert_eq!(pad.axis(GamepadAxis::LeftTrigger), 0.75);
    assert_eq!(pad.axis(GamepadAxis::RightTrigger), 0.0);
    assert_eq!(pad.stick(GamepadStick::Left), Vector2::ZERO);
    assert_eq!(pad.device().id(), PAD);
}

#[test]
fn no_touchscreen_reads_as_no_touches() {
    let input = input_after(&[&[]]);
    let screen = Touchscreen::current(&input);
    assert!(!screen.is_available());
    assert!(screen.device().is_none());
    assert_eq!(screen.touch_count(), 0);
    assert_eq!(screen.get_primary(), None);
}

#[test]
fn a_device_change_names_the_device_that_came_and_went() {
    let mut state = InputState::new();
    state.set_provider(Box::new(provider(&[])));
    state.poll_tick(0.25).unwrap();
    let connected = state.pending_device_changes.clone();
    assert_eq!(connected.len(), 4);
    assert!(
        connected
            .iter()
            .all(|change| change.kind == InputDeviceChangeKind::Connected)
    );
    assert_eq!(connected[2].device.name(), "Pad");
    state.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
    state.poll_tick(0.25).unwrap();
    // Devices go in the order the known-device map holds them.
    let mut gone = state.pending_device_changes.clone();
    gone.sort_by_key(|change| change.device.id().0);
    assert_eq!(
        gone.iter()
            .map(|change| (change.device.id(), change.kind))
            .collect::<Vec<_>>(),
        [
            (PAD, InputDeviceChangeKind::Disconnected),
            (ODD, InputDeviceChangeKind::Disconnected)
        ]
    );
    assert_eq!(gone[0].device.layout(), &InputLayouts::GAMEPAD);
}
