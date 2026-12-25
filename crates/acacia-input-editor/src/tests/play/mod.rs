use super::*;
use acacia_editor_play::{PlayComposition, PlayGamepadValue, PlayInput, PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_input::{Input, InputDeviceId};

mod clipboard;
mod clock;
mod cursor;
#[cfg(feature = "input-maps")]
mod debugger;
#[cfg(feature = "gamepad")]
mod edges;
#[cfg(feature = "input-maps")]
mod hydration;
#[cfg(feature = "project-tests")]
mod project_tests;
mod viewport;

/// A session on a plain world that reads input as a scripted one does.
fn input_backend() -> RuntimePlayBackend {
    crate::initialize_editor_registry();
    let mut backend = RuntimePlayBackend::new(&[]);
    enter_input_session(&mut backend);
    backend
}

fn enter_input_session(backend: &mut RuntimePlayBackend) {
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    backend
        .enter(PlaySessionStart::new(
            &acacia_editor_runtime::test_support::two_root_world(),
            project.path(),
        ))
        .unwrap();
    let app = backend.play_session_mut().unwrap().app_mut();
    app.add_plugin(acacia_input::InputPlugin);
    install_input_resource(app);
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

#[cfg(feature = "gamepad")]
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
        let input_res = backend.play_session().unwrap().world().resource::<Input>();
        let input = InputState::of(&input_res);
        let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
        let stick = ControlId(input.interner.lookup("Gamepad/LeftStickX").unwrap());
        let pad = input
            .raw_state
            .gamepads
            .iter()
            .find(|pad| pad.device_id == InputDeviceId(100))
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

#[cfg(not(feature = "gamepad"))]
#[test]
fn forwarded_gamepad_input_is_dropped() {
    let mut backend = input_backend();
    backend
        .send_input(gamepad(100, "South", PlayGamepadValue::Button(true)))
        .unwrap();
    backend
        .send_input(gamepad(100, "LeftStickX", PlayGamepadValue::Axis(-0.5)))
        .unwrap();
    #[cfg(feature = "project-tests")]
    Input
        .queue_test_input(
            backend.play_session_mut().unwrap(),
            &acacia_test::TestCommand::SetGamepadButton {
                device: 100,
                button: 0,
                pressed: true,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(debug_state(backend.play_session().unwrap()).unwrap().pending_events, 0);
    backend.step(1).unwrap();
    {
        let input_res = backend.play_session().unwrap().world().resource::<Input>();
        let input = InputState::of(&input_res);
        assert!(
            input
                .raw_state
                .gamepads
                .iter()
                .all(|pad| pad.device_id != InputDeviceId(100))
        );
    }
    backend.exit().unwrap();
}

#[cfg(not(feature = "input-maps"))]
#[test]
fn debugger_reports_raw_input_and_devices_without_maps() {
    let mut backend = input_backend();
    InputState::of_mut(&mut backend.play_session_mut().unwrap().world_mut().resource_mut::<Input>())
        .set_text_input_claimed(true);
    backend.send_input(PlayInput::Keys(vec!["Space".into()])).unwrap();
    backend
        .send_input(PlayInput::Pointer {
            x: 12.0,
            y: 20.0,
            buttons: vec!["LeftButton".into()],
        })
        .unwrap();
    backend.send_input(PlayInput::Text("hello".into())).unwrap();
    backend.step(1).unwrap();
    let state = debug_state(backend.play_session().unwrap()).unwrap();
    assert_eq!(state.keyboard_held, ["Keyboard/Space"]);
    assert_eq!(state.keyboard_text, "hello");
    assert_eq!(state.mouse_held, ["Mouse/LeftButton"]);
    assert_eq!(state.mouse_position, [12.0, 20.0]);
    assert!(state.devices.iter().any(|device| device.kind == "Keyboard"));
    assert!(state.devices.iter().any(|device| device.kind == "Mouse"));
    assert!(state.schemes.is_empty());
    assert!(state.users.is_empty());
    assert!(state.actions.is_empty());
    assert!(state.trace.is_empty());
    backend.exit().unwrap();
}

#[test]
fn a_forwarded_scroll_reaches_the_game_as_mouse_scroll_delta() {
    let mut backend = input_backend();
    let scroll = |backend: &RuntimePlayBackend| {
        InputState::of(&backend.play_session().unwrap().world().resource::<Input>())
            .raw_state
            .mouse
            .scroll_delta
    };
    backend.send_input(PlayInput::Scroll { x: 0.0, y: -1.0 }).unwrap();
    backend.send_input(PlayInput::Scroll { x: 0.5, y: -2.0 }).unwrap();
    backend.step(1).unwrap();
    assert_eq!(scroll(&backend), [0.5, -3.0], "a frame's wheel adds up");
    backend.step(1).unwrap();
    assert_eq!(scroll(&backend), [0.0, 0.0], "and lasts that frame only");
    assert!(backend.send_input(PlayInput::Scroll { x: f32::NAN, y: 0.0 }).is_err());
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
        let input_res = backend.play_session().unwrap().world().resource::<Input>();
        let mouse = &InputState::of(&input_res).raw_state.mouse;
        (mouse.position, mouse.delta)
    };
    let pointer = |x, y| PlayInput::Pointer {
        x,
        y,
        buttons: Vec::new(),
    };
    backend.send_input(pointer(40.0, 30.0)).unwrap();
    backend.step(1).unwrap();
    backend.send_input(PlayInput::MouseMotion { x: 3.0, y: -2.0 }).unwrap();
    backend.send_input(PlayInput::MouseMotion { x: 1.5, y: 0.5 }).unwrap();
    backend.step(1).unwrap();
    assert_eq!(
        mouse(&backend),
        ([40.0, 30.0], [4.5, -1.5]),
        "a frame's motion adds up and moves no cursor"
    );
    backend.step(1).unwrap();
    assert_eq!(mouse(&backend).1, [0.0, 0.0], "and lasts that frame only");

    backend.send_input(pointer(50.0, 30.0)).unwrap();
    backend.send_input(PlayInput::MouseMotion { x: 2.0, y: 0.0 }).unwrap();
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
    let held = |backend: &RuntimePlayBackend| debug_state(backend.play_session().unwrap()).unwrap().keyboard_held;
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
    InputState::of_mut(&mut backend.play_session_mut().unwrap().world_mut().resource_mut::<Input>())
        .set_text_input_claimed(true);
    let compose =
        |backend: &mut RuntimePlayBackend, step: PlayComposition| backend.send_input(PlayInput::Composition(step));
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
        InputState::of(&backend.play_session().unwrap().world().resource::<Input>())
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
        let input_res = backend.play_session().unwrap().world().resource::<Input>();
        let input = InputState::of(&input_res);
        input
            .providers
            .display_name(InputDeviceId(u32::MAX), &format!("Keyboard/{key}"))
            .map(|label| label.into_owned())
    };
    let message = PlayInput::KeyLabels(vec![("KeyW".into(), "Z".into()), ("Digit2".into(), "é".into())]);
    let encoded = serde_json::to_vec(&message).unwrap();
    backend.send_input(serde_json::from_slice(&encoded).unwrap()).unwrap();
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
    backend.send_input(PlayInput::Keys(vec!["KeyW".into()])).unwrap();
    backend.step(1).unwrap();
    assert!(
        debug_state(backend.play_session().unwrap())
            .unwrap()
            .keyboard_held
            .contains(&"Keyboard/KeyW".into())
    );
    backend.exit().unwrap();
}
