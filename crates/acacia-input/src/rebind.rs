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
mod tests {
    use super::*;
    use crate::control_path::{ActionId, DeviceId};
    use crate::mapping::{ActionDef, ActionMap, ActionMapSet, Binding, BindingSource};
    use crate::types::{ActionType, ActionValueType};

    fn make_request(
        expected_type: ControlBindingKind,
        cancel_path: Option<&str>,
        timeout: f64,
    ) -> RebindRequest {
        RebindRequest {
            action_id: ActionId(1),
            expected_type,
            cancel_path: cancel_path.map(|s| s.to_string()),
            timeout_secs: timeout,
        }
    }

    fn make_event(path: &str, value: ActionValue) -> RawInputEvent {
        RawInputEvent {
            device_id: DeviceId(0),
            control_path: path.to_string(),
            value,
        }
    }

    #[test]
    fn rebind_state_starts_inactive() {
        let state = RebindState::new();
        assert!(!state.is_active());
    }

    #[test]
    fn start_makes_active() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);
        assert!(state.is_active());
    }

    #[test]
    fn cancel_clears_active() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);
        state.cancel();
        assert!(!state.is_active());
    }

    #[test]
    fn poll_with_matching_button_returns_completed() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);

        let events = vec![make_event("Keyboard/Space", ActionValue::Bool(true))];
        let status = state.poll(&events, 1.0);

        assert_eq!(
            status,
            RebindStatus::Completed {
                path: "Keyboard/Space".to_string()
            }
        );
        assert!(!state.is_active());
    }

    #[test]
    fn poll_with_cancel_path_returns_canceled() {
        let mut state = RebindState::new();
        state.start(
            make_request(ControlBindingKind::Button, Some("Keyboard/Escape"), 5.0),
            0.0,
        );

        let events = vec![make_event("Keyboard/Escape", ActionValue::Bool(true))];
        let status = state.poll(&events, 1.0);

        assert_eq!(status, RebindStatus::Canceled);
        assert!(!state.is_active());
    }

    #[test]
    fn poll_with_elapsed_timeout_returns_timed_out() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Button, None, 3.0), 0.0);

        let status = state.poll(&[], 4.0);
        assert_eq!(status, RebindStatus::TimedOut);
        assert!(!state.is_active());
    }

    #[test]
    fn poll_with_no_match_returns_listening() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);

        let events = vec![make_event("Keyboard/Space", ActionValue::Bool(false))];
        let status = state.poll(&events, 1.0);
        assert_eq!(status, RebindStatus::Listening);
        assert!(state.is_active());
    }

    #[test]
    fn poll_no_active_returns_listening() {
        let mut state = RebindState::new();
        let status = state.poll(&[], 1.0);
        assert_eq!(status, RebindStatus::Listening);
    }

    #[test]
    fn poll_axis_match() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Axis, None, 5.0), 0.0);

        let events = vec![make_event(
            "Gamepad/axis/LeftStickX",
            ActionValue::Axis(0.9),
        )];
        let status = state.poll(&events, 1.0);
        assert_eq!(
            status,
            RebindStatus::Completed {
                path: "Gamepad/axis/LeftStickX".to_string()
            }
        );
    }

    #[test]
    fn poll_vector2_match() {
        let mut state = RebindState::new();
        state.start(make_request(ControlBindingKind::Vector2, None, 5.0), 0.0);

        let events = vec![make_event("Mouse/delta", ActionValue::Vector2([0.5, 0.0]))];
        let status = state.poll(&events, 1.0);
        assert_eq!(
            status,
            RebindStatus::Completed {
                path: "Mouse/delta".to_string()
            }
        );
    }

    #[test]
    fn binding_overrides_load_save_round_trip() {
        let mut overrides = BindingOverrides::default();
        overrides
            .overrides
            .insert("Gameplay.Jump".to_string(), "Keyboard/X".to_string());

        let toml_str = overrides.save().expect("save");
        let loaded = BindingOverrides::load(&toml_str).expect("load");

        assert_eq!(
            loaded.overrides.get("Gameplay.Jump").map(|s| s.as_str()),
            Some("Keyboard/X")
        );
    }

    #[test]
    fn binding_overrides_apply_modifies_binding_path() {
        let action_id = ActionId(1);

        let mut map = ActionMap::new("Gameplay");
        map.actions.insert(
            "Jump".to_string(),
            ActionDef {
                name: "Jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        map.bindings.insert(
            action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("Gameplay".to_string(), map);

        let mut overrides = BindingOverrides::default();
        overrides
            .overrides
            .insert("Gameplay.Jump".to_string(), "Keyboard/X".to_string());

        overrides.apply(&mut map_set);

        let binding = &map_set.maps["Gameplay"].bindings[&action_id][0];
        match &binding.source {
            BindingSource::Simple { path } => assert_eq!(path, "Keyboard/X"),
            _ => panic!("expected Simple binding source"),
        }
    }
}
