use crate::control_path::ActionId;
use crate::intent_log::{ActionIntent, IntentLog};
use crate::types::{ActionType, ActionValue};

#[derive(Debug, Clone)]
pub struct InputAction {
    pub action_id: ActionId,
    pub action_type: ActionType,
    pub map_name: String,
    pub action_name: String,
}

pub struct InputState;

impl InputState {
    pub fn was_pressed_this_frame(
        log: &IntentLog,
        action_id: ActionId,
        frame: u64,
        consumer_bit: Option<u8>,
    ) -> bool {
        log.was_pressed_this_frame(action_id, frame, consumer_bit)
    }

    pub fn was_released_this_frame(
        log: &IntentLog,
        action_id: ActionId,
        frame: u64,
        consumer_bit: Option<u8>,
    ) -> bool {
        log.was_released_this_frame(action_id, frame, consumer_bit)
    }

    pub fn is_pressed(log: &IntentLog, action_id: ActionId, consumer_bit: Option<u8>) -> bool {
        log.is_pressed(action_id, consumer_bit)
    }

    pub fn current_value(
        log: &IntentLog,
        action_id: ActionId,
        consumer_bit: Option<u8>,
    ) -> ActionValue {
        log.current_value(action_id, consumer_bit)
    }

    pub fn was_performed_within(
        log: &IntentLog,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> bool {
        log.was_performed_within(action_id, timestamp, window, consumer_bit)
    }

    pub fn was_released_within(
        log: &IntentLog,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> bool {
        log.was_released_within(action_id, timestamp, window, consumer_bit)
    }

    pub fn press_count(
        log: &IntentLog,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
        consumer_bit: Option<u8>,
    ) -> u32 {
        log.press_count(action_id, timestamp, window, consumer_bit)
    }

    pub fn phase_duration(log: &IntentLog, action_id: ActionId, timestamp: f64) -> f64 {
        log.phase_duration(action_id, timestamp)
    }

    pub fn read_history(
        log: &IntentLog,
        action_id: ActionId,
        timestamp: f64,
        window: f64,
    ) -> Vec<ActionIntent> {
        log.read_history(action_id, timestamp, window)
    }

    pub fn consume(log: &mut IntentLog, action_id: ActionId, frame: u64, consumer_bit: u8) {
        log.consume(action_id, frame, consumer_bit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent_log::ActionIntent;
    use crate::types::ActionPhase;

    fn make_intent(
        action_id: u32,
        phase: ActionPhase,
        value: ActionValue,
        timestamp: f64,
        frame: u64,
    ) -> ActionIntent {
        ActionIntent {
            action_id: ActionId(action_id),
            phase,
            value,
            timestamp,
            frame,
            consumed: 0,
        }
    }

    #[test]
    fn input_action_stores_correct_fields() {
        let action = InputAction {
            action_id: ActionId(7),
            action_type: ActionType::Button,
            map_name: "gameplay".to_string(),
            action_name: "jump".to_string(),
        };
        assert_eq!(action.action_id, ActionId(7));
        assert_eq!(action.action_type, ActionType::Button);
        assert_eq!(action.map_name, "gameplay");
        assert_eq!(action.action_name, "jump");
    }

    #[test]
    fn input_state_was_pressed_this_frame_delegates_to_log() {
        let mut log = IntentLog::new(16);
        log.push(make_intent(
            1,
            ActionPhase::Started,
            ActionValue::Bool(true),
            0.1,
            5,
        ));

        assert!(InputState::was_pressed_this_frame(
            &log,
            ActionId(1),
            5,
            None
        ));
        assert!(!InputState::was_pressed_this_frame(
            &log,
            ActionId(1),
            6,
            None
        ));
    }

    #[test]
    fn input_state_current_value_delegates_to_log() {
        let mut log = IntentLog::new(16);
        log.push(make_intent(
            2,
            ActionPhase::Performed,
            ActionValue::Axis(0.5),
            0.1,
            1,
        ));

        let val = InputState::current_value(&log, ActionId(2), None);
        assert_eq!(val, ActionValue::Axis(0.5));
    }

    #[test]
    fn input_state_current_value_returns_default_for_unknown_action() {
        let log = IntentLog::new(16);
        let val = InputState::current_value(&log, ActionId(99), None);
        assert_eq!(val, ActionValue::default());
    }
}
