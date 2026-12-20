//! Default `"UI"` action map (`UI/Navigate`, `UI/Submit`, `UI/Cancel`) and UI
//! action binding inspection helpers.

use crate::ActionId;
use crate::mapping::{ActionDef, ActionMap, ActionMapSet, Binding, BindingSource, CompositeBinding};
use crate::types::{ActionType, InputValueKind};
use crate::ui_bridge::UINavigateDirection;

pub const UI_MAP_NAME: &str = "UI";
pub const UI_NAVIGATE_KEY: &str = "UI/Navigate";
pub const UI_SUBMIT_KEY: &str = "UI/Submit";
pub const UI_CANCEL_KEY: &str = "UI/Cancel";

/// Ensures `"UI"` action map and standard `UI/Navigate`, `UI/Submit`,
/// `UI/Cancel` actions exist in `maps`. Authored project configs can customize
/// bindings without losing any missing standard actions.
pub(crate) fn ensure_ui_action_map(maps: &mut ActionMapSet) {
    let map = maps
        .maps
        .entry(UI_MAP_NAME.to_owned())
        .or_insert_with(|| ActionMap::new(UI_MAP_NAME));
    map.default = false;

    if !map.actions.contains_key("Navigate") {
        let id = ActionId::from_key(UI_NAVIGATE_KEY);
        map.actions.insert(
            "Navigate".to_owned(),
            ActionDef {
                name: "Navigate".to_owned(),
                key: UI_NAVIGATE_KEY.to_owned(),
                action_type: ActionType::Vector2,
                value_type: InputValueKind::Vector2,
                action_id: id,
            },
        );
        map.bindings.insert(
            id,
            vec![
                Binding {
                    id: Some("keyboard".to_owned()),
                    source: BindingSource::Composite(CompositeBinding::Directions {
                        up: "Keyboard/ArrowUp".to_owned(),
                        down: "Keyboard/ArrowDown".to_owned(),
                        left: "Keyboard/ArrowLeft".to_owned(),
                        right: "Keyboard/ArrowRight".to_owned(),
                    }),
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("keyboard_tab".to_owned()),
                    source: BindingSource::Simple {
                        path: "Keyboard/Tab".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("gamepad_dpad".to_owned()),
                    source: BindingSource::Composite(CompositeBinding::Directions {
                        up: "Gamepad/DpadUp".to_owned(),
                        down: "Gamepad/DpadDown".to_owned(),
                        left: "Gamepad/DpadLeft".to_owned(),
                        right: "Gamepad/DpadRight".to_owned(),
                    }),
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("gamepad_stick".to_owned()),
                    source: BindingSource::Usage {
                        usage: "Navigate".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
            ],
        );
    }

    if !map.actions.contains_key("Submit") {
        let id = ActionId::from_key(UI_SUBMIT_KEY);
        map.actions.insert(
            "Submit".to_owned(),
            ActionDef {
                name: "Submit".to_owned(),
                key: UI_SUBMIT_KEY.to_owned(),
                action_type: ActionType::Button,
                value_type: InputValueKind::Button,
                action_id: id,
            },
        );
        map.bindings.insert(
            id,
            vec![
                Binding {
                    id: Some("keyboard".to_owned()),
                    source: BindingSource::Simple {
                        path: "Keyboard/Enter".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("keyboard_numpad".to_owned()),
                    source: BindingSource::Simple {
                        path: "Keyboard/NumpadEnter".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("gamepad".to_owned()),
                    source: BindingSource::Simple {
                        path: "Gamepad/South".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("usage".to_owned()),
                    source: BindingSource::Usage {
                        usage: "Submit".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
            ],
        );
    }

    if !map.actions.contains_key("Cancel") {
        let id = ActionId::from_key(UI_CANCEL_KEY);
        map.actions.insert(
            "Cancel".to_owned(),
            ActionDef {
                name: "Cancel".to_owned(),
                key: UI_CANCEL_KEY.to_owned(),
                action_type: ActionType::Button,
                value_type: InputValueKind::Button,
                action_id: id,
            },
        );
        map.bindings.insert(
            id,
            vec![
                Binding {
                    id: Some("keyboard".to_owned()),
                    source: BindingSource::Simple {
                        path: "Keyboard/Escape".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("gamepad".to_owned()),
                    source: BindingSource::Simple {
                        path: "Gamepad/East".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
                Binding {
                    id: Some("usage".to_owned()),
                    source: BindingSource::Usage {
                        usage: "Cancel".to_owned(),
                    },
                    scheme: String::new(),
                    processors: Vec::new(),
                    interaction: None,
                },
            ],
        );
    }
}

/// Checks whether a keyboard press matches an authored or overridden binding for
/// a button action in `"UI"` (`UI/Submit`, `UI/Cancel`).
pub(crate) fn matches_ui_button_path(
    maps: &ActionMapSet,
    action: ActionId,
    active_scheme: &str,
    control_path: &str,
) -> bool {
    let Some(map) = maps.maps.get(UI_MAP_NAME) else {
        return false;
    };
    let Some(bindings) = map.bindings.get(&action) else {
        return false;
    };
    bindings
        .iter()
        .filter(|b| b.scheme.is_empty() || b.scheme == active_scheme)
        .any(|b| match &b.source {
            BindingSource::Simple { path } => path.eq_ignore_ascii_case(control_path),
            BindingSource::Usage { usage } => {
                (usage == "Submit" && control_path.eq_ignore_ascii_case("Keyboard/Enter"))
                    || (usage == "Cancel" && control_path.eq_ignore_ascii_case("Keyboard/Escape"))
            }
            BindingSource::Composite(CompositeBinding::OneModifier { binding, .. }) => {
                binding.eq_ignore_ascii_case(control_path)
            }
            _ => false,
        })
}

/// Checks whether a keyboard press matches a directional or sequential binding on `UI/Navigate`.
pub(crate) fn match_ui_navigate_path(
    maps: &ActionMapSet,
    action: ActionId,
    active_scheme: &str,
    control_path: &str,
    shift: bool,
) -> Option<UINavigateDirection> {
    let map = maps.maps.get(UI_MAP_NAME)?;
    let bindings = map.bindings.get(&action)?;
    for binding in bindings
        .iter()
        .filter(|b| b.scheme.is_empty() || b.scheme == active_scheme)
    {
        match &binding.source {
            BindingSource::Composite(CompositeBinding::Directions { up, down, left, right }) => {
                if up.eq_ignore_ascii_case(control_path) {
                    return Some(UINavigateDirection::Up);
                }
                if down.eq_ignore_ascii_case(control_path) {
                    return Some(UINavigateDirection::Down);
                }
                if left.eq_ignore_ascii_case(control_path) {
                    return Some(UINavigateDirection::Left);
                }
                if right.eq_ignore_ascii_case(control_path) {
                    return Some(UINavigateDirection::Right);
                }
            }
            BindingSource::Simple { path } if path.eq_ignore_ascii_case(control_path) => {
                return Some(if shift {
                    UINavigateDirection::Previous
                } else {
                    UINavigateDirection::Next
                });
            }
            BindingSource::Composite(CompositeBinding::OneModifier { binding, .. })
                if shift && binding.eq_ignore_ascii_case(control_path) =>
            {
                return Some(UINavigateDirection::Previous);
            }
            _ => {}
        }
    }
    None
}
