use super::*;
use crate::InputDeviceId;
use crate::engine::InputState;
use crate::provider::{InputDeviceDescription, InputProvider, MockProvider, QueuedInputEvent};
use acacia_core::Vector2;

const PEN: InputDeviceId = InputDeviceId(30);

fn pen_input(frames: &[&[(&str, InputValue)]]) -> Input {
    let mut state = InputState::new();
    for events in frames {
        let mut devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
        devices.push(InputDeviceDescription {
            id: PEN,
            layout: "Pen".into(),
            name: "Stylus".into(),
            platform_user: None,
            controls: Vec::new(),
        });
        let mut provider = MockProvider::with_devices(devices);
        for (path, value) in *events {
            provider.enqueue(QueuedInputEvent {
                device_id: PEN,
                control_path: (*path).to_owned().into(),
                value: value.clone(),
            });
        }
        state.set_provider(Box::new(provider));
        state.poll_tick(0.25).unwrap();
    }
    state.into_input()
}

fn device(input: &Input, id: InputDeviceId) -> InputDevice {
    input.devices().into_iter().find(|device| device.id() == id).unwrap()
}

#[test]
fn a_pen_reads_its_tip_barrel_tilt_twist_and_hover() {
    let input = pen_input(&[&[
        ("Pen/Position", InputValue::Vector2(Vector2::new(40.0, 30.0))),
        ("Pen/Tip", InputValue::Button(true)),
        ("Pen/Pressure", InputValue::Axis(0.5)),
        ("Pen/Tilt", InputValue::Vector2(Vector2::new(0.25, -0.5))),
        ("Pen/Twist", InputValue::Axis(0.75)),
        ("Pen/FirstBarrel", InputValue::Button(true)),
    ]]);
    assert!(PenDevice::of(&input, &device(&input, InputDeviceId(0))).is_none());
    let pen = PenDevice::of(&input, &device(&input, PEN)).unwrap();
    assert!(pen.device().is(&input, &InputLayouts::PEN));
    assert_eq!(pen.name(), "Stylus");
    assert!(pen.is_connected());
    assert_eq!(pen.position(), Vector2::new(40.0, 30.0));
    assert_eq!(pen.pressure(), 0.5);
    assert_eq!(pen.tilt(), Vector2::new(0.25, -0.5));
    assert_eq!(pen.twist(), 0.75);
    assert!(pen.is_pressed(PenButton::Tip));
    assert!(pen.started_this_frame(PenButton::Tip));
    assert!(pen.is_pressed(PenButton::FirstBarrel));
    assert!(!pen.is_pressed(PenButton::SecondBarrel));
    assert!(!pen.is_pressed(PenButton::Eraser));
    assert!(!pen.is_hovering());

    let input = pen_input(&[
        &[
            ("Pen/Tip", InputValue::Button(true)),
            ("Pen/Eraser", InputValue::Button(true)),
        ],
        &[
            ("Pen/Tip", InputValue::Button(false)),
            ("Pen/Hover", InputValue::Button(true)),
        ],
    ]);
    let pen = PenDevice::of(&input, &device(&input, PEN)).unwrap();
    assert!(pen.canceled_this_frame(PenButton::Tip));
    assert!(!pen.started_this_frame(PenButton::Tip));
    assert!(!pen.is_pressed(PenButton::Tip));
    assert!(pen.is_pressed(PenButton::Eraser));
    assert!(!pen.started_this_frame(PenButton::Eraser));
    assert!(pen.is_hovering());
    assert_eq!(pen.pressure(), 0.0, "an unreported control reads its rest value");
    assert_eq!(pen.position(), Vector2::ZERO);
}

#[test]
fn every_pen_button_names_its_layout_control() {
    let layouts = crate::layouts::builtin_layouts();
    for button in [
        PenButton::Tip,
        PenButton::Eraser,
        PenButton::FirstBarrel,
        PenButton::SecondBarrel,
    ] {
        let path = InputControlPath::of_pen_button(button);
        assert_eq!(path.layout(), InputLayouts::PEN);
        assert!(layouts.control(button.path()).is_some(), "{button:?}");
    }
    assert_eq!(
        InputControlPath::of_pen_button(PenButton::SecondBarrel).control_name(),
        "SecondBarrel"
    );
}
