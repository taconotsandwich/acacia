use super::*;
use acacia_input::{ControlId, Input, engine::InputState, injection::InputQueue};

#[test]
fn invalid_commands_leave_queued_controls_unchanged() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_input::engine::input_new());
    let mut pending = PendingInput::default();
    queue(
        &mut world,
        &mut pending,
        &TestCommand::Press {
            window: 0,
            key: "Space".into(),
        },
    )
    .unwrap();
    let original = pending.clone();
    for command in [
        TestCommand::Press {
            window: 0,
            key: "Unknown".into(),
        },
        TestCommand::PressMouse {
            window: 0,
            button: "Unknown".into(),
        },
        TestCommand::MovePointer {
            window: 0,
            x: f32::NAN,
            y: 0.0,
        },
        TestCommand::SetGamepadButton {
            device: u32::MAX,
            button: 0,
            pressed: true,
        },
        TestCommand::SetGamepadButton {
            device: 1,
            button: 999,
            pressed: true,
        },
        TestCommand::SetGamepadAxis {
            device: 1,
            axis: 4,
            value: -0.5,
        },
        TestCommand::SetGamepadAxis {
            device: 1,
            axis: 0,
            value: f32::INFINITY,
        },
    ] {
        assert!(queue(&mut world, &mut pending, &command).is_err());
        assert_eq!(pending, original);
    }
}

#[test]
fn accepted_commands_use_normal_polling_and_release_controls_on_cleanup() {
    let mut world = acacia_ecs::World::new();
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    // Typed text reaches gameplay while a text session holds text input.
    input.set_text_input_claimed(true);
    world.insert_resource(input.into_input());
    let mut pending = PendingInput::default();
    for command in [
        TestCommand::Press {
            window: 0,
            key: "Space".into(),
        },
        TestCommand::TypeText {
            window: 0,
            text: "hello".into(),
        },
        TestCommand::MovePointer {
            window: 0,
            x: 10.0,
            y: 20.0,
        },
        TestCommand::SetGamepadButton {
            device: 7,
            button: 0,
            pressed: true,
        },
        TestCommand::SetGamepadAxis {
            device: 7,
            axis: 0,
            value: 0.75,
        },
        TestCommand::Scroll {
            window: 0,
            x: 0.0,
            y: 2.0,
        },
    ] {
        queue(&mut world, &mut pending, &command).unwrap();
    }
    pending.apply_to(InputState::of(&world.resource::<Input>()), &provider);
    pending.finish_frame();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .poll_tick(1.0 / 60.0)
        .unwrap();
    let input_res = world.resource::<Input>();
    let input = InputState::of(&input_res);
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
    let axis = ControlId(input.interner.lookup("Gamepad/LeftStickX").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "hello");
    assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
    assert_eq!(input.raw_state.mouse.scroll_delta, [0.0, 2.0]);
    assert!(input.raw_state.gamepads[0].is_held(south));
    assert_eq!(input.raw_state.gamepads[0].axis(axis), 0.75);
    drop(input_res);
    queue(&mut world, &mut pending, &TestCommand::ReleaseAll).unwrap();
    pending.apply_to(InputState::of(&world.resource::<Input>()), &provider);
    pending.finish_frame();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .poll_tick(1.0 / 60.0)
        .unwrap();
    let input_res = world.resource::<Input>();
    let input = InputState::of(&input_res);
    assert!(input.raw_state.keyboard.is_up(space));
    assert!(input.raw_state.gamepads[0].is_up(south));
    assert_eq!(input.raw_state.gamepads[0].axis(axis), 0.0);
}

#[cfg(not(feature = "window"))]
#[test]
fn nonzero_window_input_commands_fail_without_window_package() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_input::engine::input_new());
    let mut pending = PendingInput::default();
    let error = queue(
        &mut world,
        &mut pending,
        &TestCommand::Press {
            window: 1,
            key: "Space".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error, TestInputError::NoWindowPackage { window: 1 });
}

#[test]
fn invalid_control_error_exposes_input_validation_source() {
    use std::error::Error;

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_input::engine::input_new());
    let mut pending = PendingInput::default();
    let error = queue(
        &mut world,
        &mut pending,
        &TestCommand::Press {
            window: 0,
            key: "Unknown".into(),
        },
    )
    .unwrap_err();
    assert!(matches!(error, TestInputError::InvalidControl(_)));
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<controls::InputControlValidationError>())
            .is_some()
    );
}
