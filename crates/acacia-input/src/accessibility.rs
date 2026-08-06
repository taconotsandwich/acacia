use crate::hash::HashMap;
use smallvec::SmallVec;

use crate::control_path::ActionId;
use crate::intent_log::ActionIntent;
use crate::types::{AccessibilityMode, ActionPhase};

#[derive(Debug, Clone, Default)]
pub struct AccessibilityConfig {
    pub overrides: HashMap<ActionId, AccessibilityMode>,
}

#[derive(Debug, Clone)]
pub struct AutoRepeatTimer {
    pub interval: f64,
    pub last_repeat_time: f64,
}

#[derive(Debug)]
pub struct AccessibilityState {
    pub config: AccessibilityConfig,
    pub toggle_state: HashMap<ActionId, bool>,
    pub auto_repeat_timers: HashMap<ActionId, AutoRepeatTimer>,
}

impl AccessibilityState {
    pub fn new(config: AccessibilityConfig) -> Self {
        Self {
            config,
            toggle_state: HashMap::default(),
            auto_repeat_timers: HashMap::default(),
        }
    }

    pub fn get_mode(&self, action_id: ActionId) -> AccessibilityMode {
        self.config
            .overrides
            .get(&action_id)
            .copied()
            .unwrap_or(AccessibilityMode::None)
    }

    pub fn set_mode(&mut self, action_id: ActionId, mode: AccessibilityMode) {
        self.config.overrides.insert(action_id, mode);
    }

    pub fn reset_mode(&mut self, action_id: ActionId) {
        self.config.overrides.remove(&action_id);
        self.toggle_state.remove(&action_id);
        self.auto_repeat_timers.remove(&action_id);
    }

    pub fn transform(
        &mut self,
        intent: ActionIntent,
        current_time: f64,
    ) -> SmallVec<[ActionIntent; 2]> {
        let mode = self.get_mode(intent.action_id);

        match mode {
            AccessibilityMode::None => {
                let mut out = SmallVec::new();
                out.push(intent);
                out
            }

            AccessibilityMode::HoldToTap => {
                if intent.phase == ActionPhase::Started {
                    let mut canceled = intent.clone();
                    canceled.phase = ActionPhase::Canceled;
                    let mut out = SmallVec::new();
                    out.push(intent);
                    out.push(canceled);
                    out
                } else {
                    SmallVec::new()
                }
            }

            AccessibilityMode::TapToHold | AccessibilityMode::Toggle => {
                if intent.phase == ActionPhase::Started {
                    let toggled = {
                        let entry = self.toggle_state.entry(intent.action_id).or_insert(false);
                        *entry = !*entry;
                        *entry
                    };

                    let mut out = SmallVec::new();
                    if toggled {
                        out.push(intent);
                    } else {
                        let mut canceled = intent;
                        canceled.phase = ActionPhase::Canceled;
                        out.push(canceled);
                    }
                    out
                } else {
                    SmallVec::new()
                }
            }

            AccessibilityMode::AutoRepeat => match intent.phase {
                ActionPhase::Started => {
                    self.auto_repeat_timers.insert(
                        intent.action_id,
                        AutoRepeatTimer {
                            interval: 0.1,
                            last_repeat_time: current_time,
                        },
                    );
                    let mut out = SmallVec::new();
                    out.push(intent);
                    out
                }

                ActionPhase::Performed => {
                    if let Some(timer) = self.auto_repeat_timers.get_mut(&intent.action_id) {
                        if current_time - timer.last_repeat_time >= timer.interval {
                            timer.last_repeat_time = current_time;
                            let mut repeated = intent;
                            repeated.phase = ActionPhase::Started;
                            let mut out = SmallVec::new();
                            out.push(repeated);
                            out
                        } else {
                            SmallVec::new()
                        }
                    } else {
                        SmallVec::new()
                    }
                }

                ActionPhase::Canceled => {
                    self.auto_repeat_timers.remove(&intent.action_id);
                    let mut out = SmallVec::new();
                    out.push(intent);
                    out
                }

                ActionPhase::Waiting => SmallVec::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ActionValue;

    fn make_intent(action_id: u32, phase: ActionPhase) -> ActionIntent {
        ActionIntent {
            action_id: ActionId(action_id),
            phase,
            value: ActionValue::Bool(
                phase == ActionPhase::Started || phase == ActionPhase::Performed,
            ),
            timestamp: 1.0,
            frame: 1,
            consumed: 0,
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
}
