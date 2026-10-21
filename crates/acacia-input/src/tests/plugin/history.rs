#[test]
fn was_performed_within_is_false_for_an_unfinished_hold() {
    let path = "Keyboard/W";
    let mut input = button_resource(path, "interaction = \"Hold(0.5)\"");
    poll_button_events(&mut input, vec![make_event(path, ActionValue::Bool(true))]);
    let action = ActionId(input.interner.lookup("Gameplay/Click").unwrap());
    assert!(!input
        .intent_log
        .was_performed_within(action, input.time, 1.0, None));
    for _ in 0..40 {
        poll_button_events(&mut input, vec![]);
    }
    assert!(input
        .intent_log
        .was_performed_within(action, input.time, 1.0, None));
    assert!(!input
        .intent_log
        .was_performed_within(action, input.time, 0.01, None));
}
