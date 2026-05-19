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
mod tests {
    use super::*;

    #[test]
    fn capture_started_action() {
        let action_id = ActionId(1);
        let mut log = IntentLog::new(16);
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Started,
            value: ActionValue::Bool(true),
            timestamp: 1.0,
            frame: 10,
            consumed: 0,
        });

        let fi = capture(&log, &[action_id], 10, 1.0);
        assert_eq!(fi.frame, 10);
        assert_eq!(fi.timestamp, 1.0);
        assert_eq!(fi.actions.len(), 1);
        assert_eq!(fi.actions[0].phase, ActionPhase::Started);
        assert_eq!(fi.actions[0].value, ActionValue::Bool(true));
    }

    #[test]
    fn capture_no_entries_produces_waiting_and_default_value() {
        let action_id = ActionId(99);
        let log = IntentLog::new(16);

        let fi = capture(&log, &[action_id], 1, 0.0);
        assert_eq!(fi.actions.len(), 1);
        assert_eq!(fi.actions[0].phase, ActionPhase::Waiting);
        assert_eq!(fi.actions[0].value, ActionValue::default());
    }

    #[test]
    fn capture_performed_action() {
        let action_id = ActionId(2);
        let mut log = IntentLog::new(16);
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Started,
            value: ActionValue::Bool(true),
            timestamp: 1.0,
            frame: 5,
            consumed: 0,
        });
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Performed,
            value: ActionValue::Bool(true),
            timestamp: 2.0,
            frame: 6,
            consumed: 0,
        });

        let fi = capture(&log, &[action_id], 6, 2.0);
        assert_eq!(fi.actions[0].phase, ActionPhase::Performed);
    }

    #[test]
    fn capture_canceled_action() {
        let action_id = ActionId(3);
        let mut log = IntentLog::new(16);
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Started,
            value: ActionValue::Bool(true),
            timestamp: 1.0,
            frame: 5,
            consumed: 0,
        });
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Canceled,
            value: ActionValue::Bool(false),
            timestamp: 2.0,
            frame: 6,
            consumed: 0,
        });

        let fi = capture(&log, &[action_id], 6, 2.0);
        assert_eq!(fi.actions[0].phase, ActionPhase::Canceled);
    }

    #[test]
    fn inject_pushes_intents_to_log() {
        let action_id = ActionId(10);
        let fi = FrameInput {
            frame: 3,
            timestamp: 0.5,
            actions: vec![FrameActionState {
                action_id,
                phase: ActionPhase::Started,
                value: ActionValue::Bool(true),
            }],
        };

        let mut log = IntentLog::new(16);
        inject(&fi, &mut log);

        assert!(log.was_pressed_this_frame(action_id, 3, None));
    }

    #[test]
    fn inject_skips_waiting_phase() {
        let action_id = ActionId(20);
        let fi = FrameInput {
            frame: 1,
            timestamp: 0.1,
            actions: vec![FrameActionState {
                action_id,
                phase: ActionPhase::Waiting,
                value: ActionValue::default(),
            }],
        };

        let mut log = IntentLog::new(16);
        inject(&fi, &mut log);

        assert!(!log.is_pressed(action_id, None));
        assert!(!log.was_pressed_this_frame(action_id, 1, None));
    }

    #[test]
    fn round_trip_capture_serialize_inject_query() {
        let action_id = ActionId(42);
        let mut log = IntentLog::new(16);
        log.push(ActionIntent {
            action_id,
            phase: ActionPhase::Started,
            value: ActionValue::Axis(0.8),
            timestamp: 5.0,
            frame: 100,
            consumed: 0,
        });

        let fi = capture(&log, &[action_id], 100, 5.0);
        let json = serde_json::to_string(&fi).expect("serialize");
        let fi2: FrameInput = serde_json::from_str(&json).expect("deserialize");

        let mut log2 = IntentLog::new(16);
        inject(&fi2, &mut log2);

        assert!(log2.was_pressed_this_frame(action_id, 100, None));
        assert_eq!(log2.current_value(action_id, None), ActionValue::Axis(0.8));
    }
}
