#[test]
fn was_performed_within_is_false_for_an_unfinished_hold() {
    let path = "Keyboard/KeyW";
    let mut input = button_resource(path, "interaction = \"Hold(0.5)\"");
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(true))]);
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    assert!(!input
        .primary()
        .intent_log
        .was_performed_within(action, input.time, 1.0));
    for _ in 0..40 {
        poll_button_events(&mut input, vec![]);
    }
    assert!(input
        .primary()
        .intent_log
        .was_performed_within(action, input.time, 1.0));
    assert!(!input
        .primary()
        .intent_log
        .was_performed_within(action, input.time, 0.01));
}
