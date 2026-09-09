use super::*;
use crate::ControlId;

fn apply(pending: &mut PendingInput, input: &mut InputResource, provider: &InputQueue) {
    pending.apply_to(input, provider).unwrap();
    pending.finish_frame();
}

#[test]
fn pending_play_input_preserves_click_edges_until_frame_apply() {
    let mut input = InputResource::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_pointer_held([10.0, 20.0], &["LeftButton".to_string()]);
    pending.queue_pointer_held([10.0, 20.0], &[]);
    apply(&mut pending, &mut input, &provider);
    let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());
    assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
    assert!(input.raw_state.mouse.is_down(left));
    assert!(input.raw_state.mouse.is_up(left));
    assert!(!input.raw_state.mouse.is_held(left));
    assert_eq!(pending.pending_event_count(), 0);

    apply(&mut pending, &mut input, &provider);
    assert!(!input.raw_state.mouse.is_down(left));
    assert!(!input.raw_state.mouse.is_up(left));
    assert!(!input.raw_state.mouse.is_held(left));
    assert_eq!(input.raw_state.mouse.delta, [0.0, 0.0]);
}

#[test]
fn pending_play_input_holds_keyboard_without_repeating_edges() {
    let mut input = InputResource::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_held(&["W".to_string()]);
    apply(&mut pending, &mut input, &provider);
    let w = ControlId(input.interner.lookup("Keyboard/W").unwrap());
    assert!(input.raw_state.keyboard.is_down(w));
    assert!(input.raw_state.keyboard.is_held(w));

    apply(&mut pending, &mut input, &provider);
    assert!(!input.raw_state.keyboard.is_down(w));
    assert!(input.raw_state.keyboard.is_held(w));
    pending.queue_keyboard_held(&[]);
    apply(&mut pending, &mut input, &provider);
    assert!(input.raw_state.keyboard.is_up(w));
    assert!(!input.raw_state.keyboard.is_held(w));
}

#[test]
fn pending_play_input_keeps_fast_keyboard_tap_in_one_frame() {
    let mut input = InputResource::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_held(&["Space".to_string()]);
    pending.queue_keyboard_held(&[]);
    apply(&mut pending, &mut input, &provider);
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_up(space));
    assert!(!input.raw_state.keyboard.is_held(space));
    apply(&mut pending, &mut input, &provider);
    assert!(!input.raw_state.keyboard.is_down(space));
    assert!(!input.raw_state.keyboard.is_up(space));
}

#[test]
fn pending_play_input_applies_text_for_one_frame() {
    let mut input = InputResource::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_text("Hero");
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "Hero");
    assert_eq!(pending.pending_event_count(), 0);
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
}

#[test]
fn queued_provider_uses_the_normal_application_poll_once_per_frame() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::InputPlugin);
    let queue = InputQueue::install(app.world.resource_mut::<InputResource>());
    let mut pending = PendingInput::default();
    pending.queue_key("Space", true);
    queue.queue(&pending, [0.0, 0.0]);
    pending.finish_frame();
    app.update();
    let input = app.world.resource::<InputResource>();
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    drop(input);
    queue.queue(&pending, [0.0, 0.0]);
    app.update();
    let input = app.world.resource::<InputResource>();
    assert!(!input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    drop(input);
    app.shutdown().unwrap();
}
