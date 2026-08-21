use super::*;

#[test]
fn pending_play_input_preserves_click_edges_until_frame_apply() {
    let mut input = InputResource::new();
    let mut pending = PendingPlayInput::default();

    pending.queue_pointer_held([10.0, 20.0], &["LeftButton".to_string()]);
    pending.queue_pointer_held([10.0, 20.0], &[]);

    assert_eq!(
        pending.pending_event_count(),
        3,
        "position, down edge, and deferred up edge must all remain queued"
    );

    pending.apply_to(&mut input);
    let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());

    assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
    assert!(
        input.raw_state.mouse.is_down(left),
        "quick click still exposes down edge"
    );
    assert!(
        input.raw_state.mouse.is_held(left),
        "quick click keeps a pressed frame before release"
    );
    assert!(
        !input.raw_state.mouse.is_up(left),
        "quick click release must not collapse into the down frame"
    );
    assert_eq!(pending.pending_event_count(), 1);

    pending.apply_to(&mut input);
    assert!(
        input.raw_state.mouse.is_up(left),
        "quick click exposes release on the following frame"
    );
    assert!(
        !input.raw_state.mouse.is_held(left),
        "quick click is not held after release"
    );
    assert_eq!(pending.pending_event_count(), 0);
}

#[test]
fn pending_play_input_holds_keyboard_without_repeating_edges() {
    let mut input = InputResource::new();
    let mut pending = PendingPlayInput::default();

    pending.queue_keyboard_held(&["W".to_string()]);
    pending.apply_to(&mut input);
    let w = ControlId(input.interner.lookup("Keyboard/W").unwrap());
    assert!(input.raw_state.keyboard.is_down(w));
    assert!(input.raw_state.keyboard.is_held(w));

    pending.apply_to(&mut input);
    assert!(
        !input.raw_state.keyboard.is_down(w),
        "held key must not repeat down edge without a new key transition"
    );
    assert!(input.raw_state.keyboard.is_held(w));

    pending.queue_keyboard_held(&[]);
    pending.apply_to(&mut input);
    assert!(input.raw_state.keyboard.is_up(w));
    assert!(!input.raw_state.keyboard.is_held(w));
}

#[test]
fn pending_play_input_splits_fast_keyboard_tap_across_frames() {
    let mut input = InputResource::new();
    let mut pending = PendingPlayInput::default();

    pending.queue_keyboard_held(&["Space".to_string()]);
    pending.queue_keyboard_held(&[]);
    pending.apply_to(&mut input);
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());

    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    assert!(!input.raw_state.keyboard.is_up(space));
    assert_eq!(pending.pending_event_count(), 1);

    pending.apply_to(&mut input);
    assert!(input.raw_state.keyboard.is_up(space));
    assert!(!input.raw_state.keyboard.is_held(space));
    assert_eq!(pending.pending_event_count(), 0);
}

#[test]
fn pending_play_input_applies_text_for_one_frame() {
    let mut input = InputResource::new();
    let mut pending = PendingPlayInput::default();

    pending.queue_keyboard_text("Hero");
    pending.apply_to(&mut input);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "Hero");
    assert_eq!(pending.pending_event_count(), 0);

    pending.apply_to(&mut input);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
}
