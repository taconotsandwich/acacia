use super::*;

pub(super) fn record_intent(
    mut intent: ActionIntent,
    device: Option<crate::DeviceId>,
    intent_log: &mut IntentLog,
    events: &mut Vec<ActionPhaseEvent>,
) {
    events.push(ActionPhaseEvent {
        device,
        order: intent_log.sample_order(),
        action_id: intent.action_id,
        phase: intent.phase,
        value: intent.value.clone(),
        timestamp: intent.timestamp,
        frame: intent.frame,
    });
    intent.device = device;
    intent_log.push(intent);
}
