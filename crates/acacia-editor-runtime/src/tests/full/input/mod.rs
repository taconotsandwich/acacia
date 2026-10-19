use super::*;
use crate::RuntimePlayBackend;
use acacia_editor_play::{PlayGamepadValue, PlayInput, PlayModeBackend};
use acacia_input::DeviceId;

/// A session on a plain world that reads input as a scripted one does.
fn input_backend() -> RuntimePlayBackend {
    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(
            &crate::full::tests::two_root_world(),
            std::path::Path::new("."),
        )
        .unwrap();
    install_input_resource(&mut backend.session.as_mut().unwrap().app);
    backend
}

fn gamepad(pad: u32, control: &str, value: PlayGamepadValue) -> PlayInput {
    PlayInput::Gamepad {
        pad,
        control: control.to_owned(),
        value,
    }
}

#[test]
fn mouse_button_validation_requires_canonical_names() {
    assert!(canonical_mouse_button_name("LeftButton").is_ok());
    assert!(canonical_mouse_button_name("RightButton").is_ok());
    assert!(canonical_mouse_button_name("leftButton").is_err());
    assert!(canonical_mouse_button_name("Left").is_err());
}

#[test]
fn a_forwarded_gamepad_reaches_the_game_as_its_own_pad() {
    let mut backend = input_backend();
    backend
        .send_input(gamepad(100, "South", PlayGamepadValue::Button(true)))
        .unwrap();
    backend
        .send_input(gamepad(100, "LeftStickX", PlayGamepadValue::Axis(-0.5)))
        .unwrap();
    backend.step(1).unwrap();
    {
        let input = backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InputResource>();
        let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
        let stick = ControlId(input.interner.lookup("Gamepad/LeftStickX").unwrap());
        let pad = input
            .raw_state
            .gamepads
            .iter()
            .find(|pad| pad.device_id == DeviceId(100))
            .expect("the forwarded pad is one of the game's pads");
        assert!(pad.is_down(south) && pad.is_held(south));
        assert_eq!(pad.axis(stick), -0.5);
    }

    for (control, value) in [
        ("Jump", PlayGamepadValue::Button(true)),
        ("LeftStickX", PlayGamepadValue::Button(true)),
        ("South", PlayGamepadValue::Axis(1.0)),
        ("LeftStickX", PlayGamepadValue::Axis(1.5)),
        ("LeftTrigger", PlayGamepadValue::Axis(-0.5)),
        ("LeftStickY", PlayGamepadValue::Axis(f32::NAN)),
    ] {
        assert!(
            backend.send_input(gamepad(100, control, value)).is_err(),
            "{control} {value:?} is no control a pad has"
        );
    }
    assert!(
        backend
            .send_input(gamepad(u32::MAX, "South", PlayGamepadValue::Button(true)))
            .is_err(),
        "the keyboard's id is no pad's"
    );
    backend.exit().unwrap();
}
