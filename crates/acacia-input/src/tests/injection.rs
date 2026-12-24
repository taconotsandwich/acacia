use super::*;
use crate::{ControlId, Input};

fn apply(pending: &mut PendingInput, input: &mut InputState, provider: &InputQueue) {
    pending.apply_to(input, provider);
    pending.finish_frame();
    input.poll_tick(1.0 / 60.0).unwrap();
}

#[test]
fn pending_play_input_preserves_click_edges_until_frame_apply() {
    let mut input = InputState::new();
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
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_held(&["KeyW".to_string()]);
    apply(&mut pending, &mut input, &provider);
    let w = ControlId(input.interner.lookup("Keyboard/KeyW").unwrap());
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
    let mut input = InputState::new();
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
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    input.set_text_input_claimed(true);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_text("Hero");
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "Hero");
    assert_eq!(pending.pending_event_count(), 0);
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
}

/// A built game gives gameplay no committed text while its text input is off,
/// so text the editor injects is dropped the same way. Keys still arrive.
#[test]
fn injected_commit_is_dropped_when_text_input_is_disabled() {
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_keyboard_text("Hero");
    pending.queue_key("Space", true);
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_down(space), "keys still arrive");
}

/// A built game's window reports a composition only while its text input
/// is on, and always reports one ending, so injected composition reaches the
/// keyboard the same way.
#[test]
fn injected_composition_reaches_the_keyboard_only_while_text_input_is_claimed() {
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_composition_started();
    pending.queue_composition_updated("ni", Some((2, 2)));
    apply(&mut pending, &mut input, &provider);
    assert_eq!(
        input.raw_state.keyboard.composition(),
        &crate::raw::TextComposition::default(),
        "no text input, no composition"
    );

    input.set_text_input_claimed(true);
    pending.queue_composition_started();
    pending.queue_composition_updated("ni", Some((2, 2)));
    apply(&mut pending, &mut input, &provider);
    let composition = input.raw_state.keyboard.composition();
    assert!(composition.enabled);
    assert_eq!(composition.preedit, "ni");
    assert_eq!(composition.selection, Some((2, 2)));

    input.set_text_input_claimed(false);
    pending.queue_composition_ended();
    apply(&mut pending, &mut input, &provider);
    assert_eq!(
        input.raw_state.keyboard.composition(),
        &crate::raw::TextComposition::default(),
        "a composition ends even after the text input is released"
    );
}

#[test]
fn queued_provider_uses_the_normal_application_poll_once_per_frame() {
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(crate::InputPlugin);
    let queue = InputQueue::install(InputState::of_mut(&mut app.world.resource_mut::<Input>()));
    let mut pending = PendingInput::default();
    pending.queue_key("Space", true);
    pending.apply_to(InputState::of(&app.world.resource::<Input>()), &queue);
    pending.finish_frame();
    app.update();
    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    drop(input_res);
    pending.apply_to(InputState::of(&app.world.resource::<Input>()), &queue);
    app.update();
    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    assert!(!input.raw_state.keyboard.is_down(space));
    assert!(input.raw_state.keyboard.is_held(space));
    drop(input_res);
    app.shutdown().unwrap();
}

#[test]
fn registering_the_input_plugin_twice_keeps_one_poll_per_frame() {
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(crate::InputPlugin);
    app.add_plugin(crate::InputPlugin);
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.125);
    app.update();
    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    assert_eq!(input.frame, 1);
    assert_eq!(input.time, 0.125);
    assert_eq!(input.frame_delta, 0.125);
    drop(input_res);
    app.shutdown().unwrap();
}

#[test]
fn injected_gamepads_keep_independent_edges_and_release_axes() {
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_gamepad_button(10, "South", true);
    pending.queue_gamepad_button(10, "South", false);
    pending.queue_gamepad_button(20, "South", true);
    pending.queue_gamepad_axis(20, "LeftStickX", 0.75);
    apply(&mut pending, &mut input, &provider);
    let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
    let axis = ControlId(input.interner.lookup("Gamepad/LeftStickX").unwrap());
    let pads = &input.raw_state.gamepads;
    assert_eq!(pads.len(), 2);
    assert_eq!(pads[0].device_id, crate::InputDeviceId(10));
    assert!(pads[0].is_down(south));
    assert!(pads[0].is_up(south));
    assert!(!pads[0].is_held(south));
    assert_eq!(pads[1].device_id, crate::InputDeviceId(20));
    assert!(pads[1].is_held(south));
    assert_eq!(pads[1].axis(axis), 0.75);

    apply(&mut pending, &mut input, &provider);
    assert!(!input.raw_state.gamepads[1].is_down(south));
    assert!(input.raw_state.gamepads[1].is_held(south));
    pending.release_all();
    apply(&mut pending, &mut input, &provider);
    assert!(input.raw_state.gamepads[1].is_up(south));
    assert!(!input.raw_state.gamepads[1].is_held(south));
    assert_eq!(input.raw_state.gamepads[1].axis(axis), 0.0);
}

#[test]
fn injected_wheel_accumulates_then_clears_each_frame() {
    let mut input = InputState::new();
    let provider = InputQueue::install(&mut input);
    let mut pending = PendingInput::default();
    pending.queue_scroll([1.0, 2.0]);
    pending.queue_scroll([-0.5, 3.0]);
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.mouse.scroll_delta, [0.5, 5.0]);
    apply(&mut pending, &mut input, &provider);
    assert_eq!(input.raw_state.mouse.scroll_delta, [0.0, 0.0]);
}
