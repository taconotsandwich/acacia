#[test]
fn invalid_event_does_not_drop_a_release_in_the_same_poll() {
    use crate::types::ActionPhase::Canceled;
    let mut input = button_resource("Keyboard/KeyW", "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/KeyW", InputValue::Bool(true))],
    );
    assert!(input.primary().intent_log.is_pressed(action));

    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/KeyW", InputValue::Bool(false)),
            make_event("Gamepad/LeftStickX", InputValue::Axis(f32::NAN)),
        ],
    );

    let w = ControlId(input.interner.lookup("Keyboard/KeyW").unwrap());
    assert!(!input.raw_state.keyboard.is_held(w), "W is released");
    assert!(!input.primary().intent_log.is_pressed(action));
    assert_eq!(button_phases(&input), vec![Canceled]);
    assert!(
        input
            .raw_state
            .gamepads
            .iter()
            .all(|pad| pad.axes.is_empty()),
        "the NaN axis event never reaches device state"
    );
}

#[test]
fn hold_completes_after_real_time_not_frame_count() {
    use crate::types::ActionPhase::Performed;
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_resource(PendingInputProviders::default());
    let mut input = button_resource("Keyboard/KeyW", "interaction = \"Hold(0.5)\"");
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(make_event("Keyboard/KeyW", InputValue::Bool(true)));
    input.set_provider(Box::new(provider));
    app.add_resource(input.into_input());
    app.add_event::<DeviceConnectedEvent>();
    app.add_event::<DeviceDisconnectedEvent>();
    app.add_event::<ControlSchemeChanged>();
    app.add_event::<InputUnpairedDeviceUse>();
    app.add_event::<crate::InputRebindFinished>();
    app.add_event::<crate::ActionEvent>();
    app.add_system(Phase::EarlyUpdate, input_poll);

    // W goes down on the first frame and stays held at 120 frames a second.
    let mut performed_after = None;
    for frame in 0..90 {
        acacia_app::engine::TimeState::of_mut(app.world
            .resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(1.0 / 120.0);
        app.update();
        if button_phases(InputState::of(&app.world.resource::<Input>())).contains(&Performed) {
            performed_after = Some(frame);
            break;
        }
    }
    assert_eq!(
        performed_after,
        Some(60),
        "a 0.5 s hold performs 60 frames after the press at 120 frames a second"
    );
}
