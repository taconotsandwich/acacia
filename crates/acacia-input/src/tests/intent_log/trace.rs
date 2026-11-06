use super::*;

#[test]
fn trace_is_ordered_across_actions_bounded_and_not_consumed() {
    let mut log = IntentLog::new(2);
    for (action, phase) in [
        (4, ActionPhase::Started),
        (2, ActionPhase::Performed),
        (4, ActionPhase::Performed),
        (4, ActionPhase::Canceled),
    ] {
        let mut intent = make_intent(action, phase, 1.0, 1);
        intent.device = Some(crate::DeviceId(u32::MAX));
        log.push(intent);
    }
    let trace = log.read_trace(0);
    assert_eq!(
        trace.iter().map(|entry| entry.sequence).collect::<Vec<_>>(),
        [2, 3, 4]
    );
    assert!(
        trace
            .iter()
            .all(|entry| entry.device == Some(crate::DeviceId(u32::MAX)))
    );
    assert_eq!(log.read_trace(0), trace);
    assert_eq!(log.read_trace(3), trace[2..]);
    assert!(log.read_trace(4).is_empty());
    assert_eq!(log.read_history(ActionId(4), 1.0, 1.0).len(), 2);
}

#[test]
fn settings_reload_keeps_trace_sequences_monotonic() {
    let mut input = crate::InputResource::new();
    let user = input.primary_mut();
    user.intent_log
        .push(make_intent(1, ActionPhase::Started, 0.1, 1));
    let cursor = user.intent_log.read_trace(0)[0].sequence;
    user.reset_action_state(4, crate::accessibility::AccessibilityConfig::default());
    assert!(user.intent_log.read_trace(0).is_empty());
    user.intent_log
        .push(make_intent(1, ActionPhase::Canceled, 0.2, 2));
    let trace = user.intent_log.read_trace(cursor);
    assert_eq!(trace.len(), 1);
    assert!(trace[0].sequence > cursor);
}
