#[test]
fn button_performs_once_on_the_press_frame() {
    use crate::types::ActionPhase::{Performed, Started};
    let mut input = button_resource("Keyboard/Space", "");
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    assert_eq!(button_phases(&input), vec![Started, Performed]);
    for _ in 0..3 {
        poll_button_events(&mut input, vec![]);
        assert!(button_phases(&input).is_empty());
    }
}

#[test]
fn press_and_release_in_one_frame_start_perform_and_cancel() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let mut input = button_resource("Keyboard/Space", "");
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Space", InputValue::Button(true)),
            make_event("Keyboard/Space", InputValue::Button(false)),
        ],
    );
    assert_eq!(button_phases(&input), vec![Started, Performed, Canceled]);
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    assert!(!input.primary().intent_log.is_pressed(action));
}

#[test]
fn vector2_performs_once_when_it_leaves_zero() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let mut input = move_resource();
    let path = "XRController/Left/Thumbstick";
    poll_button_events(
        &mut input,
        vec![make_event(path, InputValue::Vector2(Vector2::new(0.5, 0.0)))],
    );
    assert_eq!(button_phases(&input), vec![Started, Performed]);
    poll_button_events(
        &mut input,
        vec![make_event(path, InputValue::Vector2(Vector2::new(0.8, 0.0)))],
    );
    assert!(button_phases(&input).is_empty());
    let action = input.action_maps.action_id("Gameplay/Move").unwrap();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.75, 0.0))
    );
    poll_button_events(
        &mut input,
        vec![make_event(path, InputValue::Vector2(Vector2::ZERO))],
    );
    assert_eq!(button_phases(&input), vec![Canceled]);
}
