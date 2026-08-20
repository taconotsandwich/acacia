use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::control_path::ActionId;
use crate::mapping::BindingSource;
use crate::provider::RawInputEvent;
use crate::types::{ActionValue, ControlBindingKind};

#[derive(Debug, Clone)]
pub struct RebindRequest {
    pub action_id: ActionId,
    pub expected_type: ControlBindingKind,
    pub cancel_path: Option<String>,
    pub timeout_secs: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RebindStatus {
    Listening,
    Completed { path: String },
    Canceled,
    TimedOut,
}

#[derive(Debug)]
struct ActiveRebind {
    request: RebindRequest,
    start_time: f64,
}

#[derive(Debug)]
pub struct RebindState {
    active: Option<ActiveRebind>,
}

impl RebindState {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn start(&mut self, request: RebindRequest, current_time: f64) {
        self.active = Some(ActiveRebind {
            request,
            start_time: current_time,
        });
    }

    pub fn cancel(&mut self) {
        self.active = None;
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn poll(&mut self, events: &[RawInputEvent], current_time: f64) -> RebindStatus {
        let Some(active) = &self.active else {
            return RebindStatus::Listening;
        };

        if current_time - active.start_time > active.request.timeout_secs {
            self.active = None;
            return RebindStatus::TimedOut;
        }

        let cancel_path = active.request.cancel_path.as_deref();
        let expected_type = active.request.expected_type;

        for event in events {
            if let Some(cp) = cancel_path {
                if event.control_path == cp {
                    self.active = None;
                    return RebindStatus::Canceled;
                }
            }

            let matches = match expected_type {
                ControlBindingKind::None => false,
                ControlBindingKind::Button => matches!(&event.value, ActionValue::Bool(true)),
                ControlBindingKind::Axis => {
                    matches!(&event.value, ActionValue::Axis(v) if *v != 0.0)
                }
                ControlBindingKind::Vector2 => {
                    matches!(&event.value, ActionValue::Vector2([x, y]) if *x != 0.0 || *y != 0.0)
                }
            };

            if matches {
                let path = event.control_path.clone();
                self.active = None;
                return RebindStatus::Completed { path };
            }
        }

        RebindStatus::Listening
    }
}

impl Default for RebindState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BindingOverrides {
    pub overrides: HashMap<String, String>,
}

impl BindingOverrides {
    /// Apply overrides to the given action map set.
    ///
    /// Each override key is of the form `"MapName.ActionName"` optionally
    /// suffixed with `"@SchemeName"` (e.g. `"Gameplay.Jump@keyboard_mouse"`).
    /// When a scheme suffix is present, only bindings whose `scheme` field
    /// matches that suffix are patched. When no suffix is present (or when
    /// the scheme is empty), **all** bindings for the action are patched.
    pub fn apply(&self, action_maps: &mut crate::mapping::ActionMapSet) {
        for (action_path, new_path) in &self.overrides {
            let (action_key, override_scheme) = if let Some(at_pos) = action_path.find('@') {
                let (key, scheme) = action_path.split_at(at_pos);
                (key, &scheme[1..])
            } else {
                (action_path.as_str(), "")
            };

            let parts: Vec<&str> = action_key.splitn(2, '.').collect();
            if parts.len() != 2 {
                continue;
            }
            let (map_name, action_name) = (parts[0], parts[1]);

            if let Some(map) = action_maps.maps.get_mut(map_name) {
                if let Some(action_def) = map.actions.get(action_name) {
                    let action_id = action_def.action_id;
                    if let Some(bindings) = map.bindings.get_mut(&action_id) {
                        for binding in bindings.iter_mut() {
                            let scheme_matches =
                                override_scheme.is_empty() || binding.scheme == override_scheme;
                            if scheme_matches {
                                binding.source = BindingSource::Simple {
                                    path: new_path.clone(),
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn load(toml_str: &str) -> Result<BindingOverrides, toml::de::Error> {
        toml::from_str(toml_str)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn save(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
}

#[cfg(test)]
#[path = "tests/rebind/mod.rs"]
mod tests;
