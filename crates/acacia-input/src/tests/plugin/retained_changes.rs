fn resource_with_pending_change() -> InputResource {
    let mut input = InputResource::new();
    input.pending_scheme_changes.push(SchemeChangedEvent {
        old_scheme: None,
        new_scheme: "gamepad".to_string(),
    });
    input
}

fn assert_change_is_pending(input: &InputResource) {
    assert_eq!(input.pending_scheme_changes.len(), 1);
    assert_eq!(input.pending_scheme_changes[0].new_scheme, "gamepad");
}

#[test]
fn poll_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input.poll_tick().expect("poll without provider events");
    assert_change_is_pending(&input);
}

#[test]
fn injected_poll_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input.inject_frame_input(FrameInput {
        frame: 1,
        timestamp: 0.0,
        actions: Vec::new(),
    });
    input.poll_tick().expect("poll injected frame");
    assert_change_is_pending(&input);
}

#[test]
fn raw_resolution_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input.resolve_current_raw_state();
    assert_change_is_pending(&input);
}
