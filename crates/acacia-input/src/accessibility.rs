use crate::hash::HashMap;
use smallvec::SmallVec;

use crate::control_path::ActionId;
use crate::intent_log::ActionIntent;
use crate::types::{AccessibilityMode, ActionPhase};

pub(crate) type AuthoredAccessibility = HashMap<String, AccessibilityMode>;

pub(crate) fn resolve_authored_accessibility(
    bindings: &AuthoredAccessibility,
    maps: &crate::mapping::ActionMapSet,
) -> AccessibilityConfig {
    AccessibilityConfig {
        overrides: bindings
            .iter()
            .filter_map(|(path, mode)| maps.action_id(path).map(|action| (action, *mode)))
            .collect(),
    }
}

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
    runtime_overrides: HashMap<ActionId, AccessibilityMode>,
    pub config: AccessibilityConfig,
    pub toggle_state: HashMap<ActionId, bool>,
    pub auto_repeat_timers: HashMap<ActionId, AutoRepeatTimer>,
}

impl AccessibilityState {
    pub fn new(config: AccessibilityConfig) -> Self {
        Self {
            runtime_overrides: HashMap::default(),
            config,
            toggle_state: HashMap::default(),
            auto_repeat_timers: HashMap::default(),
        }
    }

    pub fn get_mode(&self, action_id: ActionId) -> AccessibilityMode {
        self.runtime_overrides
            .get(&action_id)
            .or_else(|| self.config.overrides.get(&action_id))
            .copied()
            .unwrap_or(AccessibilityMode::None)
    }

    pub fn set_mode(&mut self, action_id: ActionId, mode: AccessibilityMode) {
        self.runtime_overrides.insert(action_id, mode);
    }

    pub fn reset_mode(&mut self, action_id: ActionId) {
        self.runtime_overrides.remove(&action_id);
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
#[path = "tests/accessibility/mod.rs"]
mod tests;
