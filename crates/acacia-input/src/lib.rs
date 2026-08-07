pub mod accessibility;
pub mod action;
pub mod config;
pub mod context;
pub mod control_path;
pub mod cursor;
pub mod hash;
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

#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct InputSettings {
    pub default_scheme: Option<String>,
    pub log_capacity: usize,
    /// Raw `[input]` sub-table from the source `.acaciadata` file, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_map: Option<Table>,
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

impl InputSettings {
    fn validate(&self) -> Result<(), SettingsError> {
        if self
            .default_scheme
            .as_ref()
            .is_some_and(|scheme| scheme.trim().is_empty())
        {
            return Err(SettingsError::InvalidValue {
                field: "default_scheme".to_string(),
                message: "scheme name cannot be empty".to_string(),
            });
        }
        if self.log_capacity == 0 {
            return Err(SettingsError::InvalidValue {
                field: "log_capacity".to_string(),
                message: "must be greater than zero".to_string(),
            });
        }
        i64::try_from(self.log_capacity).map_err(|_| SettingsError::InvalidValue {
            field: "log_capacity".to_string(),
            message: format!("{} is outside the i64 range", self.log_capacity),
        })?;
        Ok(())
    }

    fn runtime_config(&self) -> Result<Option<crate::config::InputConfig>, SettingsError> {
        self.validate()?;
        let Some(map_table) = self.action_map.as_ref() else {
            return Ok(None);
        };
        let mut input_table = map_table.clone();
        if !input_table.contains_key("default_scheme") {
            if let Some(scheme) = &self.default_scheme {
                input_table.insert("default_scheme".to_string(), Value::String(scheme.clone()));
            }
        }
        if !input_table.contains_key("log_capacity") {
            let capacity =
                i64::try_from(self.log_capacity).map_err(|_| SettingsError::InvalidValue {
                    field: "log_capacity".to_string(),
                    message: format!("{} is outside the i64 range", self.log_capacity),
                })?;
            input_table.insert("log_capacity".to_string(), Value::Integer(capacity));
        }
        let mut wrapped = Table::new();
        wrapped.insert("input".to_string(), Value::Table(input_table));
        crate::config::InputConfig::from_value(Value::Table(wrapped))
            .map(Some)
            .map_err(|error| SettingsError::InvalidValue {
                field: "input".to_string(),
                message: error.to_string(),
            })
    }
}

impl SettingsProvider for InputSettings {
    const KEY: &'static str = "input";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();

        let default_scheme = match table.get("default_scheme") {
            None => defaults.default_scheme,
            Some(value) => {
                let scheme = value.as_str().ok_or_else(|| SettingsError::InvalidValue {
                    field: "default_scheme".to_string(),
                    message: "expected a string".to_string(),
                })?;
                if scheme.trim().is_empty() {
                    return Err(SettingsError::InvalidValue {
                        field: "default_scheme".to_string(),
                        message: "scheme name cannot be empty".to_string(),
                    });
                }
                Some(scheme.to_string())
            }
        };

        let log_capacity = match table.get("log_capacity") {
            None => defaults.log_capacity,
            Some(value) => {
                let raw = value
                    .as_integer()
                    .ok_or_else(|| SettingsError::InvalidValue {
                        field: "log_capacity".to_string(),
                        message: "expected an integer".to_string(),
                    })?;
                let capacity = usize::try_from(raw).map_err(|_| SettingsError::InvalidValue {
                    field: "log_capacity".to_string(),
                    message: format!("{raw} is outside the usize range"),
                })?;
                if capacity == 0 {
                    return Err(SettingsError::InvalidValue {
                        field: "log_capacity".to_string(),
                        message: "must be greater than zero".to_string(),
                    });
                }
                capacity
            }
        };

        let action_map = match table.get("input") {
            None => None,
            Some(value) => Some(
                value
                    .as_table()
                    .ok_or_else(|| SettingsError::InvalidValue {
                        field: "input".to_string(),
                        message: "expected a table".to_string(),
                    })?
                    .clone(),
            ),
        };

        Ok(Self {
            default_scheme,
            log_capacity,
            action_map,
        })
    }

    fn prepare_apply(
        self,
        world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        let Some(config) = self.runtime_config()? else {
            return Ok(Box::new(move |world| {
                world.insert_resource(self);
            }));
        };
        let resource = world
            .get_resource::<plugin::InputResource>()
            .ok_or_else(|| SettingsError::InvalidValue {
                field: "input".to_string(),
                message: "InputResource is not installed".to_string(),
            })?;
        let prepared = resource.prepare_reload_config(&config).map_err(|error| {
            SettingsError::InvalidValue {
                field: "input".to_string(),
                message: error.to_string(),
            }
        })?;
        Ok(Box::new(move |world| {
            world
                .get_resource_mut::<plugin::InputResource>()
                .expect("InputResource disappeared after settings preparation")
                .apply_prepared_config(prepared);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for InputSettings {
    const DISPLAY_NAME: &'static str = "Input";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();

        if let Some(scheme) = &self.default_scheme {
            table.insert("default_scheme".to_string(), Value::String(scheme.clone()));
        }

        let log_capacity =
            i64::try_from(self.log_capacity).map_err(|_| SettingsError::InvalidValue {
                field: "log_capacity".to_string(),
                message: format!("{} is outside the i64 range", self.log_capacity),
            })?;
        table.insert("log_capacity".to_string(), Value::Integer(log_capacity));

        if let Some(map) = &self.action_map {
            table.insert("input".to_string(), Value::Table(map.clone()));
        }

        Ok(table)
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
    fn from_value_table_captures_action_map_sub_table() {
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
        let table: Table = toml::from_str(toml_text).unwrap();
        let settings = InputSettings::from_value_table(&table).unwrap();
        assert_eq!(settings.default_scheme.as_deref(), Some("KeyboardMouse"));
        assert_eq!(settings.log_capacity, 64);
        let map = settings.action_map.as_ref().expect("action_map captured");
        assert!(map.contains_key("maps"), "captured [input] block has maps");
    }

    #[test]
    fn prepared_apply_merges_top_level_provider_fields_into_input_config() {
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
        let table: Table = toml::from_str(toml_text).unwrap();
        let settings = InputSettings::from_value_table(&table).unwrap();

        let mut world = World::new();
        world.insert_resource(plugin::InputResource::new());

        let apply = settings.prepare_apply(&world).unwrap();
        apply(&mut world);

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
    fn prepared_apply_merges_action_map_into_input_resource() {
        let table: Table = toml::from_str(FLARE_INPUT_TOML).unwrap();
        let settings = InputSettings::from_value_table(&table).unwrap();

        let mut world = World::new();
        world.insert_resource(plugin::InputResource::new());

        let apply = settings.prepare_apply(&world).unwrap();
        apply(&mut world);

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

    /// `from_value` must yield the same `InputConfig` as the text
    /// `from_toml` path for an `[input]`-wrapped document, so `prepare_apply`
    /// can skip the TOML serialize/parse round-trip.
    #[test]
    fn from_value_matches_from_toml_text() {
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
        let table: Table = toml::from_str(text).unwrap();
        let via_value = crate::config::InputConfig::from_value(Value::Table(table)).unwrap();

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

    #[test]
    fn present_provider_fields_require_their_declared_types_and_ranges() {
        let mut wrong_type = Table::new();
        wrong_type.insert("default_scheme".to_string(), Value::Integer(1));
        assert!(InputSettings::from_value_table(&wrong_type).is_err());

        let mut negative = Table::new();
        negative.insert("log_capacity".to_string(), Value::Integer(-1));
        assert!(InputSettings::from_value_table(&negative).is_err());

        let mut zero = Table::new();
        zero.insert("log_capacity".to_string(), Value::Integer(0));
        assert!(InputSettings::from_value_table(&zero).is_err());

        let mut wrong_map_type = Table::new();
        wrong_map_type.insert("input".to_string(), Value::String("map".to_string()));
        assert!(InputSettings::from_value_table(&wrong_map_type).is_err());
    }

    #[test]
    fn action_map_requires_input_resource_before_world_mutation() {
        let mut input = Table::new();
        input.insert("maps".to_string(), Value::Table(Table::new()));
        let settings = InputSettings {
            action_map: Some(input),
            ..InputSettings::default()
        };
        let original = InputSettings {
            default_scheme: Some("Original".to_string()),
            ..InputSettings::default()
        };
        let mut world = World::new();
        world.insert_resource(original.clone());

        let error = settings
            .prepare_apply(&world)
            .err()
            .expect("missing InputResource must reject the settings");

        assert!(error.to_string().contains("InputResource is not installed"));
        assert_eq!(world.resource::<InputSettings>(), &original);
    }

    #[test]
    fn programmatic_invalid_settings_are_rejected_before_world_mutation() {
        let settings = InputSettings {
            default_scheme: Some(" ".to_string()),
            log_capacity: 0,
            action_map: None,
        };
        let original = InputSettings::default();
        let mut world = World::new();
        world.insert_resource(original.clone());

        assert!(settings.prepare_apply(&world).is_err());
        assert_eq!(world.resource::<InputSettings>(), &original);
    }

    #[test]
    fn invalid_action_map_does_not_mutate_input_resource() {
        let table: Table = toml::from_str(
            r#"
[input.maps.gameplay.actions.Move]
type = "Unknown"
"#,
        )
        .unwrap();
        let settings = InputSettings::from_value_table(&table).unwrap();
        let mut world = World::new();
        world.insert_resource(plugin::InputResource::new());

        let error = settings
            .prepare_apply(&world)
            .err()
            .expect("invalid action map must reject the settings");

        assert!(error.to_string().contains("unknown action type"));
        let resource = world.resource::<plugin::InputResource>();
        assert!(resource.interner.is_empty());
        assert!(resource.action_maps.maps.is_empty());
    }
}
