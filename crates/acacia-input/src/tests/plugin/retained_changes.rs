fn resource_with_pending_change() -> InputState {
    let mut input = InputState::new();
    let user = input.primary_user();
    input
        .primary_mut()
        .pending_scheme_changes
        .push(ControlSchemeChanged {
            user,
            previous: crate::mapping::ControlScheme::NONE,
            current: crate::mapping::ControlScheme::named("gamepad"),
            frame: 0,
        });
    input
}

fn assert_change_is_pending(input: &InputState) {
    let changes = &input.primary().pending_scheme_changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].current.name, "gamepad");
}

#[test]
fn poll_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input
        .poll_tick(1.0 / 60.0)
        .expect("poll without provider events");
    assert_change_is_pending(&input);
}

#[test]
fn injected_poll_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input.primary_mut().inject_frame_input(FrameInput {
        delta_actions: Vec::new(),
        frame: 1,
        timestamp: 0.0,
        actions: Vec::new(),
        actuated: Vec::new(),
    });
    input.poll_tick(1.0 / 60.0).expect("poll injected frame");
    assert_change_is_pending(&input);
}

#[test]
fn raw_resolution_preserves_undrained_scheme_changes() {
    let mut input = resource_with_pending_change();
    input.resolve_current_raw_state(1.0 / 60.0);
    assert_change_is_pending(&input);
}
