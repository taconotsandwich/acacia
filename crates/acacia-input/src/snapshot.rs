use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::intent_log::{ActionIntent, IntentLog};
use crate::types::{ActionPhase, ActionValue};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameActionState {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameInput {
    pub frame: u64,
    pub timestamp: f64,
    /// States in event order within each action, including both edges of short clicks.
    pub actions: Vec<FrameActionState>,
}

pub fn capture(
    intent_log: &IntentLog,
    action_ids: &[ActionId],
    frame: u64,
    timestamp: f64,
) -> FrameInput {
    let mut actions = Vec::with_capacity(action_ids.len());

    for &action_id in action_ids {
        let events = intent_log.frame_intents(action_id, frame);
        if !events.is_empty() {
            actions.extend(events.into_iter().map(|intent| FrameActionState {
                action_id,
                phase: intent.phase,
                value: intent.value.clone(),
            }));
            continue;
        }
        let value = intent_log.current_value(action_id, None);
        let pressed = intent_log.is_pressed(action_id, None);
        let started = intent_log.was_pressed_this_frame(action_id, frame, None);
        let released = intent_log.was_released_this_frame(action_id, frame, None);

        let phase = if started {
            ActionPhase::Started
        } else if pressed && !started {
            ActionPhase::Performed
        } else if released {
            ActionPhase::Canceled
        } else {
            ActionPhase::Waiting
        };

        actions.push(FrameActionState {
            action_id,
            phase,
            value,
        });
    }

    FrameInput {
        frame,
        timestamp,
        actions,
    }
}

pub fn inject(frame_input: &FrameInput, intent_log: &mut IntentLog) {
    for state in &frame_input.actions {
        if state.phase == ActionPhase::Waiting {
            continue;
        }

        let intent = ActionIntent {
            action_id: state.action_id,
            phase: state.phase,
            value: state.value.clone(),
            timestamp: frame_input.timestamp,
            frame: frame_input.frame,
            consumed: 0,
        };

        intent_log.push(intent);
    }
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
