use super::resolve::{neutral_value, record_intent};
use super::*;
use crate::accessibility::AccessibilityState;
use crate::intent_log::{ActionIntent, IntentLog};
use crate::interaction::Interaction;
use crate::plugin::ActionPhaseEvent;

#[allow(clippy::too_many_arguments)]
pub(crate) fn cancel_inactive_bindings(
    action_maps: &ActionMapSet,
    active_maps: &[String],
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    events: &mut Vec<ActionPhaseEvent>,
    time: f64,
    frame: u64,
) {
    let mut active = Vec::new();
    action_maps.active_action_ids_for_map_names_into(active_maps, &mut active);
    let mut tracked: Vec<_> = prev_values.keys().copied().collect();
    for id in intent_log
        .actuated_action_ids()
        .chain(intent_log.passthrough_action_ids())
    {
        if !tracked.contains(&id) {
            tracked.push(id);
        }
    }
    let inactive: Vec<_> = tracked
        .into_iter()
        .filter(|id| !active.contains(id))
        .collect();
    for action_id in inactive {
        cancel_action(
            action_id,
            intent_log,
            accessibility,
            prev_values,
            interaction_states,
            events,
            time,
            frame,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cancel_action(
    action_id: ActionId,
    intent_log: &mut IntentLog,
    accessibility: &mut AccessibilityState,
    prev_values: &mut HashMap<ActionId, ActionValue>,
    interaction_states: &mut HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    events: &mut Vec<ActionPhaseEvent>,
    time: f64,
    frame: u64,
) {
    let previous = prev_values
        .remove(&action_id)
        .unwrap_or_else(|| intent_log.current_value(action_id));
    let value = neutral_value(&previous);
    if intent_log.is_pressed(action_id) {
        record_intent(
            ActionIntent {
                action_id,
                phase: ActionPhase::Canceled,
                value: value.clone(),
                timestamp: time,
                frame,
                ..Default::default()
            },
            intent_log.action_device(action_id),
            intent_log,
            events,
        );
    }
    intent_log.set_current_value(action_id, value, false);
    intent_log.set_action_device(action_id, None);
    intent_log.clear_binding_samples(action_id);
    intent_log.clear_passthrough_values(action_id);
    interaction_states.remove(&action_id);
    accessibility.toggle_state.remove(&action_id);
    accessibility.auto_repeat_timers.remove(&action_id);
}
