pub mod accessibility;
pub mod action;
pub mod config;
pub mod context;
pub mod control_path;
pub mod cursor;
pub mod intent_log;
pub mod interaction;
pub mod mapping;
pub mod plugin;
pub mod processor;
pub mod provider;
#[cfg(feature = "gilrs")]
pub mod provider_gilrs;
pub mod raw;
pub mod rebind;
pub mod snapshot;
pub mod types;

pub use context::{ContextStack, InputContext, InputContextDescriptor};
pub use control_path::{ActionId, ControlId, ControlPathInterner, DeviceId};
pub use cursor::{CursorLockMode, CursorMode, CursorState};
pub use intent_log::{ActionIntent, IntentLog};
pub use interaction::{Interaction, InteractionDescriptor, PressMode};
pub use mapping::ActionMapSet;
pub use plugin::{ActionEvent, InputPlugin, InputResource, SchemeChangedEvent};
pub use provider::{InputProvider, InputProviderRegistry, RawInputEvent};
pub use snapshot::{FrameActionState, FrameInput};
pub use types::*;

// ---------------------------------------------------------------------------
// InputSettings (project-level settings for input.acaciadata)
// ---------------------------------------------------------------------------

use acacia_app::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsSchema,
    SettingsSection,
};
use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputSettings {
    pub default_scheme: Option<String>,
    pub log_capacity: usize,
    /// Raw `[input]` sub-table from the source `.acaciadata` file, if
    /// present. Carried verbatim so `apply_to_world` can re-parse it into an
    /// [`crate::config::InputConfig`] and merge the action map into the
    /// world's [`plugin::InputResource`] at boot. `None` when the project's
    /// input file has no `[input]` block (settings-only files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_map: Option<toml::Table>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            default_scheme: Some("KeyboardMouse".to_string()),
            log_capacity: 120,
            action_map: None,
        }
    }
}

impl Resource for InputSettings {}

impl SettingsProvider for InputSettings {
    const KEY: &'static str = "input";
    const DISPLAY_NAME: &'static str = "Input";

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();

        let default_scheme = if let Some(v) = table.get("default_scheme") {
            v.as_str().map(|s| s.to_string())
        } else {
            defaults.default_scheme
        };

        let log_capacity = table
            .get("log_capacity")
            .and_then(|v| v.as_integer())
            .map(|v| v as usize)
            .unwrap_or(defaults.log_capacity);

        // Capture the `[input]` sub-table so apply_to_world can wire the
        // action map into the runtime InputResource.
        let action_map = table.get("input").and_then(|v| v.as_table()).cloned();

        Ok(Self {
            default_scheme,
            log_capacity,
            action_map,
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();

        match &self.default_scheme {
            Some(scheme) => {
                table.insert(
                    "default_scheme".to_string(),
                    toml::Value::String(scheme.clone()),
                );
            }
            None => {
                // Omit the key when None so the file stays clean.
            }
        }

        table.insert(
            "log_capacity".to_string(),
            toml::Value::Integer(self.log_capacity as i64),
        );

        if let Some(map) = &self.action_map {
            table.insert("input".to_string(), toml::Value::Table(map.clone()));
        }

        Ok(table)
    }

    fn apply_to_world(&self, world: &mut acacia_ecs::World) {
        let Some(map_table) = self.action_map.as_ref() else {
            return;
        };

        // Wrap the captured sub-table back into the `[input]` shape expected by
        // `InputConfig::from_toml_value`. ProjectSettings keeps provider fields such as
        // `default_scheme` and `log_capacity` at the top level, so fold them into
        // the runtime input config when the action-map table does not override
        // them.
        let mut input_table = map_table.clone();
        if !input_table.contains_key("default_scheme") {
            if let Some(scheme) = &self.default_scheme {
                input_table.insert(
                    "default_scheme".to_string(),
                    toml::Value::String(scheme.clone()),
                );
            }
        }
        if !input_table.contains_key("log_capacity") {
            input_table.insert(
                "log_capacity".to_string(),
                toml::Value::Integer(self.log_capacity as i64),
            );
        }
        let mut wrapped = toml::Table::new();
        wrapped.insert("input".to_string(), toml::Value::Table(input_table));

        let config = match crate::config::InputConfig::from_toml_value(toml::Value::Table(wrapped))
        {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("failed to parse input.acaciadata action map: {e}");
                return;
            }
        };

        let Some(resource) = world.get_resource_mut::<plugin::InputResource>() else {
            tracing::warn!(
                "InputResource not present; skipping action-map apply. \
                 Ensure InputPlugin is built before settings load."
            );
            return;
        };

        if let Err(e) = resource.reload_config(&config) {
            tracing::warn!("InputResource::reload_config failed: {e}");
        }
    }

    fn has_companion() -> bool {
        true
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "General".to_string(),
                fields: vec![
                    SettingsFieldDef {
                        key: "default_scheme".to_string(),
                        label: "Default Scheme".to_string(),
                        field_type: SettingsFieldType::Enum,
                        tooltip: Some(
                            "Default input scheme when no device is detected".to_string(),
                        ),
                        range: None,
                        variants: Some(vec![
                            "KeyboardMouse".to_string(),
                            "Gamepad".to_string(),
                            "Touch".to_string(),
                        ]),
                    },
                    SettingsFieldDef {
                        key: "log_capacity".to_string(),
                        label: "Log Capacity".to_string(),
                        field_type: SettingsFieldType::Int,
                        tooltip: Some(
                            "Number of input events to keep in the debug log".to_string(),
                        ),
                        range: None,
                        variants: None,
                    },
                ],
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn from_toml_table_captures_action_map_sub_table() {
        let toml_text = r#"
type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 64

[input]
default_scheme = "KeyboardMouse"
log_capacity = 64

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"
"#;
        let table: toml::Table = toml::from_str(toml_text).unwrap();
        let settings = InputSettings::from_toml_table(&table).unwrap();
        assert_eq!(settings.default_scheme.as_deref(), Some("KeyboardMouse"));
        assert_eq!(settings.log_capacity, 64);
        let map = settings.action_map.as_ref().expect("action_map captured");
        assert!(map.contains_key("maps"), "captured [input] block has maps");
    }

    #[test]
    fn apply_to_world_merges_top_level_provider_fields_into_input_config() {
        let toml_text = r#"
type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 64

[input.schemes.KeyboardMouse]
devices = ["Keyboard", "Mouse"]

[input.maps.Player.actions.Click]
type = "Button"

[[input.maps.Player.actions.Click.bindings]]
scheme = "KeyboardMouse"
path = "Mouse/LeftButton"
"#;
        let table: toml::Table = toml::from_str(toml_text).unwrap();
        let settings = InputSettings::from_toml_table(&table).unwrap();

        let mut world = World::new();
        world.insert_resource(plugin::InputResource::new());

        settings.apply_to_world(&mut world);

        let resource = world
            .get_resource::<plugin::InputResource>()
            .expect("InputResource present");
        assert_eq!(
            resource.action_maps.active_scheme.as_deref(),
            Some("KeyboardMouse")
        );
        assert!(
            resource.action_maps.maps.contains_key("Player"),
            "Player action map loaded"
        );
    }

    /// Mirror of the action-map block in
    /// `acacia-flare/settings/project/input.acaciadata`. Verifies that the
    /// settings path resolves `MoveUp` to W + ArrowUp through the runtime
    /// `InputResource`.
    const FLARE_INPUT_TOML: &str = r#"
type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 120

[input]
default_scheme = "KeyboardMouse"
log_capacity = 120

[input.schemes.KeyboardMouse]
devices = ["Keyboard", "Mouse"]

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/ArrowUp"
"#;

    #[test]
    fn apply_to_world_merges_action_map_into_input_resource() {
        let table: toml::Table = toml::from_str(FLARE_INPUT_TOML).unwrap();
        let settings = InputSettings::from_toml_table(&table).unwrap();

        let mut world = World::new();
        world.insert_resource(plugin::InputResource::new());

        settings.apply_to_world(&mut world);

        let resource = world
            .get_resource::<plugin::InputResource>()
            .expect("InputResource present");
        let gameplay = resource
            .action_maps
            .maps
            .get("gameplay")
            .expect("gameplay action map was merged in");
        let move_up = gameplay
            .actions
            .get("MoveUp")
            .expect("MoveUp action present");
        let bindings = gameplay
            .bindings
            .get(&move_up.action_id)
            .expect("MoveUp has bindings");

        let paths: Vec<&str> = bindings
            .iter()
            .filter_map(|b| match &b.source {
                crate::mapping::BindingSource::Simple { path } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            paths.contains(&"Keyboard/W"),
            "expected Keyboard/W bound to MoveUp, got {paths:?}"
        );
        assert!(
            paths.contains(&"Keyboard/ArrowUp"),
            "expected Keyboard/ArrowUp bound to MoveUp, got {paths:?}"
        );
    }

    /// `from_toml_value` must yield the same `InputConfig` as the text
    /// `from_toml` path for an `[input]`-wrapped document, so `apply_to_world`
    /// can skip the TOML serialize/parse round-trip.
    #[test]
    fn from_toml_value_matches_from_toml_text() {
        let text = r#"
[input]
default_scheme = "KeyboardMouse"
log_capacity = 64

[input.schemes.KeyboardMouse]
devices = ["Keyboard", "Mouse"]

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"
"#;
        let via_text = crate::config::InputConfig::from_toml(text).unwrap();
        let value: toml::Value = toml::from_str(text).unwrap();
        let via_value = crate::config::InputConfig::from_toml_value(value).unwrap();

        assert_eq!(via_text.log_capacity, via_value.log_capacity);
        assert_eq!(via_text.default_scheme, via_value.default_scheme);
        assert_eq!(via_text.simulate_touch, via_value.simulate_touch);

        let mut text_maps: Vec<&String> = via_text.maps.keys().collect();
        let mut value_maps: Vec<&String> = via_value.maps.keys().collect();
        text_maps.sort();
        value_maps.sort();
        assert_eq!(text_maps, value_maps);

        let mut text_schemes: Vec<&String> = via_text.schemes.keys().collect();
        let mut value_schemes: Vec<&String> = via_value.schemes.keys().collect();
        text_schemes.sort();
        value_schemes.sort();
        assert_eq!(text_schemes, value_schemes);
    }
}
