#[test]
fn invalid_event_does_not_drop_a_release_in_the_same_poll() {
    use crate::types::ActionPhase::Canceled;
    let mut input = button_resource("Keyboard/W", "");
    let action = ActionId(input.interner.lookup("Gameplay/Click").unwrap());
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/W", ActionValue::Bool(true))],
    );
    assert!(input.intent_log.is_pressed(action, None));

    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/W", ActionValue::Bool(false)),
            make_event("Gamepad/LeftStickX", ActionValue::Axis(f32::NAN)),
        ],
    );

    let w = ControlId(input.interner.lookup("Keyboard/W").unwrap());
    assert!(!input.raw_state.keyboard.is_held(w), "W is released");
    assert!(!input.intent_log.is_pressed(action, None));
    assert_eq!(button_phases(&input), vec![Canceled]);
    assert!(
        input.raw_state.gamepads.is_empty(),
        "the NaN axis event never reaches device state"
    );
}
