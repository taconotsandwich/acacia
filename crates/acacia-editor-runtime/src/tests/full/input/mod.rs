use super::*;
use crate::RuntimePlayBackend;
use acacia_editor_play::{PlayComposition, PlayGamepadValue, PlayInput, PlayModeBackend};
use acacia_input::DeviceId;

mod debugger;
mod edges;

/// A session on a plain world that reads input as a scripted one does.
fn input_backend() -> RuntimePlayBackend {
    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(
            &crate::full::tests::two_root_world(),
            std::path::Path::new("."),
        )
        .unwrap();
    let app = &mut backend.session.as_mut().unwrap().app;
    app.add_plugin(acacia_input::InputPlugin);
    install_input_resource(app);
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

#[test]
fn a_forwarded_scroll_reaches_the_game_as_mouse_scroll_delta() {
    let mut backend = input_backend();
    let scroll = |backend: &RuntimePlayBackend| {
        backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InputResource>()
            .raw_state
            .mouse
            .scroll_delta
    };
    backend
        .send_input(PlayInput::Scroll { x: 0.0, y: -1.0 })
        .unwrap();
    backend
        .send_input(PlayInput::Scroll { x: 0.5, y: -2.0 })
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(scroll(&backend), [0.5, -3.0], "a frame's wheel adds up");
    backend.step(1).unwrap();
    assert_eq!(scroll(&backend), [0.0, 0.0], "and lasts that frame only");
    assert!(
        backend
            .send_input(PlayInput::Scroll {
                x: f32::NAN,
                y: 0.0
            })
            .is_err()
    );
    backend.exit().unwrap();
}

/// While the game holds the cursor the editor forwards the mouse's raw motion,
/// and the game reads it as Mouse/Delta, as a built game reads a locked
/// cursor's movement. The motion moves no cursor, and a frame without any
/// takes the pointer's move as before.
#[test]
fn locked_cursor_motion_reaches_mouse_delta() {
    let mut backend = input_backend();
    let mouse = |backend: &RuntimePlayBackend| {
        let mouse = &backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InputResource>()
            .raw_state
            .mouse;
        (mouse.position, mouse.delta)
    };
    let pointer = |x, y| PlayInput::Pointer {
        x,
        y,
        buttons: Vec::new(),
    };
    backend.send_input(pointer(40.0, 30.0)).unwrap();
    backend.step(1).unwrap();
    backend
        .send_input(PlayInput::MouseMotion { x: 3.0, y: -2.0 })
        .unwrap();
    backend
        .send_input(PlayInput::MouseMotion { x: 1.5, y: 0.5 })
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        mouse(&backend),
        ([40.0, 30.0], [4.5, -1.5]),
        "a frame's motion adds up and moves no cursor"
    );
    backend.step(1).unwrap();
    assert_eq!(mouse(&backend).1, [0.0, 0.0], "and lasts that frame only");

    backend.send_input(pointer(50.0, 30.0)).unwrap();
    backend
        .send_input(PlayInput::MouseMotion { x: 2.0, y: 0.0 })
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        mouse(&backend),
        ([50.0, 30.0], [2.0, 0.0]),
        "the motion, not the pointer's move, is the frame's delta"
    );
    backend.send_input(pointer(60.0, 30.0)).unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        mouse(&backend).1,
        [10.0, 0.0],
        "a frame without motion takes the pointer's move"
    );
    assert!(
        backend
            .send_input(PlayInput::MouseMotion {
                x: f32::INFINITY,
                y: 0.0
            })
            .is_err()
    );
    backend.exit().unwrap();
}

#[test]
fn one_unknown_key_name_does_not_block_the_others() {
    let mut backend = input_backend();
    let held = |backend: &RuntimePlayBackend| {
        debug_state(backend.session.as_ref().unwrap())
            .unwrap()
            .keyboard_held
    };
    let keys = |names: &[&str]| PlayInput::Keys(names.iter().map(|&name| name.into()).collect());
    let error = backend
        .send_input(keys(&["KeyA", "NoSuchKey", "Space"]))
        .expect_err("the unknown key is reported");
    assert!(error.to_string().contains("NoSuchKey"), "{error}");
    backend.step(1).unwrap();
    assert_eq!(
        held(&backend),
        ["Keyboard/KeyA", "Keyboard/Space"],
        "the game holds the keys it knows"
    );

    backend.send_input(keys(&["Space"])).unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        held(&backend),
        ["Keyboard/Space"],
        "and lets go of them as a known set would"
    );
    backend.exit().unwrap();
}

/// Composition the Game View forwards reaches the game's keyboard while a
/// text session holds the game's text input; a selection that is not a range
/// of the preedit's text is refused rather than handed to the game.
#[test]
fn forwarded_composition_reaches_the_games_keyboard() {
    let mut backend = input_backend();
    backend
        .session
        .as_mut()
        .unwrap()
        .app
        .world
        .resource_mut::<InputResource>()
        .set_text_input_claimed(true);
    let compose = |backend: &mut RuntimePlayBackend, step: PlayComposition| {
        backend.send_input(PlayInput::Composition(step))
    };
    compose(&mut backend, PlayComposition::Started).unwrap();
    compose(
        &mut backend,
        PlayComposition::Updated {
            text: "にほ".into(),
            selection: Some((3, 6)),
        },
    )
    .unwrap();
    let error = compose(
        &mut backend,
        PlayComposition::Updated {
            text: "にほ".into(),
            selection: Some((1, 3)),
        },
    )
    .expect_err("a selection inside a character is refused");
    assert!(error.to_string().contains("1..3"), "{error}");
    backend.step(1).unwrap();
    let composition = |backend: &RuntimePlayBackend| {
        backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InputResource>()
            .raw_state
            .keyboard
            .composition()
            .clone()
    };
    let composing = composition(&backend);
    assert!(composing.enabled, "{composing:?}");
    assert_eq!(
        (composing.preedit.as_str(), composing.selection),
        ("にほ", Some((3, 6)))
    );

    compose(&mut backend, PlayComposition::Ended).unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        composition(&backend),
        acacia_input::raw::TextComposition::default(),
        "and ends when the Game View's composition ends"
    );
    backend.exit().unwrap();
}

#[test]
fn play_child_key_display_name_uses_the_editor_labels() {
    use acacia_input::InputProvider;
    let mut backend = input_backend();
    let label = |backend: &RuntimePlayBackend, key: &str| {
        let input = backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InputResource>();
        input
            .providers
            .display_name(DeviceId(u32::MAX), &format!("Keyboard/{key}"))
            .map(|label| label.into_owned())
    };
    let message = PlayInput::KeyLabels(vec![
        ("KeyW".into(), "Z".into()),
        ("Digit2".into(), "é".into()),
    ]);
    let encoded = serde_json::to_vec(&message).unwrap();
    backend
        .send_input(serde_json::from_slice(&encoded).unwrap())
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(label(&backend, "KeyW").as_deref(), Some("Z"));
    assert_eq!(label(&backend, "Digit2").as_deref(), Some("é"));
    assert_eq!(label(&backend, "KeyQ").as_deref(), Some("Q"));
    backend.step(1).unwrap();
    assert_eq!(label(&backend, "KeyW").as_deref(), Some("Z"));
    backend
        .send_input(PlayInput::KeyLabels(vec![("KeyQ".into(), "A".into())]))
        .unwrap();
    backend.step(1).unwrap();
    assert_eq!(label(&backend, "KeyW").as_deref(), Some("W"));
    assert_eq!(label(&backend, "KeyQ").as_deref(), Some("A"));
    assert!(
        backend
            .send_input(PlayInput::KeyLabels(vec![
                ("KeyW".into(), "invalid batch".into()),
                ("UnknownKey".into(), "?".into()),
            ]))
            .is_err()
    );
    backend.step(1).unwrap();
    assert_eq!(label(&backend, "KeyW").as_deref(), Some("W"));
    assert_eq!(label(&backend, "KeyQ").as_deref(), Some("A"));
    backend
        .send_input(PlayInput::Keys(vec!["KeyW".into()]))
        .unwrap();
    backend.step(1).unwrap();
    assert!(
        debug_state(backend.session.as_ref().unwrap())
            .unwrap()
            .keyboard_held
            .contains(&"Keyboard/KeyW".into())
    );
    backend.exit().unwrap();
}
