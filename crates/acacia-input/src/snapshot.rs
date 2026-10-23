use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::intent_log::{ActionIntent, IntentLog};
use crate::plugin::ActionPhaseEvent;
use crate::types::{ActionPhase, ActionValue};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameActionState {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameInput {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delta_actions: Vec<ActionId>,
    pub frame: u64,
    pub timestamp: f64,
    pub actions: Vec<FrameActionState>,
    pub actuated: Vec<FrameActionState>,
}

pub fn capture(
    intent_log: &IntentLog,
    action_ids: &[ActionId],
    phase_events: &[ActionPhaseEvent],
    frame: u64,
    timestamp: f64,
) -> FrameInput {
    let actions = phase_events
        .iter()
        .filter(|event| event.frame == frame && event.phase != ActionPhase::Waiting)
        .map(|event| FrameActionState {
            action_id: event.action_id,
            phase: event.phase,
            value: event.value.clone(),
        })
        .collect();
    let mut held = action_ids.to_vec();
    held.sort_by_key(|action| action.0);
    held.dedup();
    let actuated = held
        .iter()
        .copied()
        .filter(|action| intent_log.is_pressed(*action))
        .map(|action_id| FrameActionState {
            action_id,
            phase: intent_log.current_phase(action_id),
            value: intent_log.current_value(action_id),
        })
        .collect();
    FrameInput {
        delta_actions: held
            .iter()
            .copied()
            .filter(|action| intent_log.sample_is_delta(*action))
            .collect(),
        frame,
        timestamp,
        actions,
        actuated,
    }
}

pub fn inject(frame_input: &FrameInput, intent_log: &mut IntentLog) {
    intent_log.reset_sample_deltas();
    intent_log.reset_action_devices();
    for action in &frame_input.delta_actions {
        intent_log.set_sample_delta(*action, true);
    }
    let previous = intent_log.actuated_action_ids().collect::<Vec<_>>();
    for action in previous {
        let value = crate::mapping::neutral_value(&intent_log.current_value(action));
        intent_log.set_current_value(action, value, false);
    }
    for state in &frame_input.actions {
        if state.phase == ActionPhase::Waiting {
            continue;
        }
        intent_log.push(ActionIntent {
            action_id: state.action_id,
            phase: state.phase,
            value: state.value.clone(),
            timestamp: frame_input.timestamp,
            frame: frame_input.frame,
            ..Default::default()
        });
        let value = if state.phase == ActionPhase::Canceled {
            crate::mapping::neutral_value(&state.value)
        } else {
            state.value.clone()
        };
        intent_log.set_current_value(state.action_id, value, false);
    }
    for state in &frame_input.actuated {
        intent_log.set_current_value(state.action_id, state.value.clone(), state.value.as_bool());
        intent_log.set_current_phase(state.action_id, state.phase);
    }
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
