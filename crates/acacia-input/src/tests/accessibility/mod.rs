use super::*;
use crate::types::ActionValue;

fn make_intent(action_id: u64, phase: ActionPhase) -> ActionIntent {
    ActionIntent {
        action_id: ActionId(action_id),
        phase,
        value: ActionValue::Bool(phase == ActionPhase::Started || phase == ActionPhase::Performed),
        timestamp: 1.0,
        frame: 1,
        ..Default::default()
    }
}

fn default_state() -> AccessibilityState {
    AccessibilityState::new(AccessibilityConfig::default())
}

#[test]
fn none_mode_passes_through_unchanged() {
    let mut state = default_state();
    let intent = make_intent(1, ActionPhase::Started);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Started);
    assert_eq!(result[0].action_id, ActionId(1));
}

#[test]
fn none_mode_passes_performed_unchanged() {
    let mut state = default_state();
    let intent = make_intent(1, ActionPhase::Performed);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Performed);
}

#[test]
fn hold_to_tap_started_emits_started_then_canceled() {
    let mut state = default_state();
    state.set_mode(ActionId(2), AccessibilityMode::HoldToTap);
    let intent = make_intent(2, ActionPhase::Started);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].phase, ActionPhase::Started);
    assert_eq!(result[1].phase, ActionPhase::Canceled);
}

#[test]
fn hold_to_tap_performed_suppressed() {
    let mut state = default_state();
    state.set_mode(ActionId(2), AccessibilityMode::HoldToTap);
    let intent = make_intent(2, ActionPhase::Performed);
    let result = state.transform(intent, 1.0);
    assert!(result.is_empty());
}

#[test]
fn hold_to_tap_canceled_suppressed() {
    let mut state = default_state();
    state.set_mode(ActionId(2), AccessibilityMode::HoldToTap);
    let intent = make_intent(2, ActionPhase::Canceled);
    let result = state.transform(intent, 1.0);
    assert!(result.is_empty());
}

#[test]
fn toggle_first_started_emits_started() {
    let mut state = default_state();
    state.set_mode(ActionId(3), AccessibilityMode::Toggle);
    let intent = make_intent(3, ActionPhase::Started);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Started);
}

#[test]
fn toggle_second_started_emits_canceled() {
    let mut state = default_state();
    state.set_mode(ActionId(3), AccessibilityMode::Toggle);
    let intent = make_intent(3, ActionPhase::Started);
    state.transform(intent.clone(), 1.0);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Canceled);
}

#[test]
fn toggle_third_started_emits_started_again() {
    let mut state = default_state();
    state.set_mode(ActionId(3), AccessibilityMode::Toggle);
    let intent = make_intent(3, ActionPhase::Started);
    state.transform(intent.clone(), 1.0);
    state.transform(intent.clone(), 1.0);
    let result = state.transform(intent, 1.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Started);
}

#[test]
fn toggle_performed_suppressed() {
    let mut state = default_state();
    state.set_mode(ActionId(3), AccessibilityMode::Toggle);
    let intent = make_intent(3, ActionPhase::Performed);
    let result = state.transform(intent, 1.0);
    assert!(result.is_empty());
}

#[test]
fn auto_repeat_started_emits_started() {
    let mut state = default_state();
    state.set_mode(ActionId(4), AccessibilityMode::AutoRepeat);
    let intent = make_intent(4, ActionPhase::Started);
    let result = state.transform(intent, 0.0);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Started);
}

#[test]
fn auto_repeat_performed_before_interval_suppressed() {
    let mut state = default_state();
    state.set_mode(ActionId(4), AccessibilityMode::AutoRepeat);
    let started = make_intent(4, ActionPhase::Started);
    state.transform(started, 0.0);
    let performed = make_intent(4, ActionPhase::Performed);
    let result = state.transform(performed, 0.05);
    assert!(result.is_empty());
}

#[test]
fn auto_repeat_performed_after_interval_emits_started() {
    let mut state = default_state();
    state.set_mode(ActionId(4), AccessibilityMode::AutoRepeat);
    let started = make_intent(4, ActionPhase::Started);
    state.transform(started, 0.0);
    let performed = make_intent(4, ActionPhase::Performed);
    let result = state.transform(performed, 0.15);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Started);
}

#[test]
fn auto_repeat_canceled_emits_canceled_and_clears_timer() {
    let mut state = default_state();
    state.set_mode(ActionId(4), AccessibilityMode::AutoRepeat);
    let started = make_intent(4, ActionPhase::Started);
    state.transform(started, 0.0);
    let canceled = make_intent(4, ActionPhase::Canceled);
    let result = state.transform(canceled, 0.5);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].phase, ActionPhase::Canceled);
    assert!(!state.auto_repeat_timers.contains_key(&ActionId(4)));
}

#[test]
fn get_mode_defaults_to_none() {
    let state = default_state();
    assert_eq!(state.get_mode(ActionId(99)), AccessibilityMode::None);
}

#[test]
fn set_mode_updates_override() {
    let mut state = default_state();
    state.set_mode(ActionId(5), AccessibilityMode::HoldToTap);
    assert_eq!(state.get_mode(ActionId(5)), AccessibilityMode::HoldToTap);
}

#[test]
fn reset_mode_removes_override_and_toggle_state() {
    let mut state = default_state();
    state.set_mode(ActionId(6), AccessibilityMode::Toggle);
    state.toggle_state.insert(ActionId(6), true);
    state.reset_mode(ActionId(6));
    assert_eq!(state.get_mode(ActionId(6)), AccessibilityMode::None);
    assert!(!state.toggle_state.contains_key(&ActionId(6)));
}
