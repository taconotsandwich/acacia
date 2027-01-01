#[test]
fn toggle_keeps_its_live_value_after_the_physical_release() {
    use crate::types::{AccessibilityMode, ActionPhase};
    let path = "Keyboard/Space";
    let mut input = button_resource(path, "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .primary_mut()
        .accessibility
        .set_mode(action, AccessibilityMode::Toggle);
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(true))]);
    assert_eq!(
        button_phases(&input),
        vec![ActionPhase::Started, ActionPhase::Performed]
    );
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(false))]);
    assert!(button_phases(&input).is_empty());
    assert!(input.primary().intent_log.is_pressed(action));
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Button(true)
    );
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(true))]);
    assert_eq!(button_phases(&input), vec![ActionPhase::Canceled]);
    assert!(!input.primary().intent_log.is_pressed(action));
}

#[test]
fn hold_to_tap_performs_then_finishes_inactive_while_physically_held() {
    use crate::types::{AccessibilityMode, ActionPhase};
    let path = "Keyboard/Space";
    let mut input = button_resource(path, "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .primary_mut()
        .accessibility
        .set_mode(action, AccessibilityMode::HoldToTap);
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(true))]);
    assert_eq!(
        button_phases(&input),
        vec![
            ActionPhase::Started,
            ActionPhase::Performed,
            ActionPhase::Canceled
        ]
    );
    assert!(!input.primary().intent_log.is_pressed(action));
    poll_button_events(&mut input, vec![]);
    assert!(button_phases(&input).is_empty());
    assert!(!input.primary().intent_log.is_pressed(action));
}

#[test]
fn auto_repeat_keeps_its_timer_without_public_held_performed_events() {
    use crate::types::{AccessibilityMode, ActionPhase};
    let path = "Keyboard/Space";
    let mut input = button_resource(path, "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .primary_mut()
        .accessibility
        .set_mode(action, AccessibilityMode::AutoRepeat);
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(true))]);
    assert_eq!(
        button_phases(&input),
        vec![ActionPhase::Started, ActionPhase::Performed]
    );
    let mut repeats = 0;
    for _ in 0..9 {
        poll_button_events(&mut input, vec![]);
        assert!(!button_phases(&input).contains(&ActionPhase::Performed));
        repeats += button_phases(&input)
            .iter()
            .filter(|phase| **phase == ActionPhase::Started)
            .count();
    }
    assert_eq!(repeats, 1);
    poll_button_events(&mut input, vec![make_event(path, InputValue::Button(false))]);
    assert_eq!(button_phases(&input), vec![ActionPhase::Canceled]);
    for _ in 0..9 {
        poll_button_events(&mut input, vec![]);
        assert!(button_phases(&input).is_empty());
    }
}

#[test]
fn vector_accessibility_preserves_the_live_value_type() {
    use crate::types::AccessibilityMode;
    let path = "XRController/Left/Thumbstick";
    for mode in [
        AccessibilityMode::Toggle,
        AccessibilityMode::TapToHold,
        AccessibilityMode::HoldToTap,
    ] {
        let mut input = move_resource();
        let action = input.action_maps.action_id("Gameplay/Move").unwrap();
        input.primary_mut().accessibility.set_mode(action, mode);
        poll_button_events(
            &mut input,
            vec![make_event(path, InputValue::Vector2(Vector2::new(0.8, 0.0)))],
        );
        let expected = if mode == AccessibilityMode::HoldToTap {
            [0.0, 0.0]
        } else {
            [0.75, 0.0]
        };
        assert_eq!(
            input.primary().intent_log.current_value(action),
            InputValue::Vector2(Vector2::from_array(expected))
        );
        poll_button_events(
            &mut input,
            vec![make_event(path, InputValue::Vector2(Vector2::ZERO))],
        );
        assert_eq!(
            input.primary().intent_log.current_value(action),
            InputValue::Vector2(Vector2::from_array(expected))
        );
        assert_eq!(
            input.primary().intent_log.is_pressed(action),
            mode != AccessibilityMode::HoldToTap
        );
    }
}
