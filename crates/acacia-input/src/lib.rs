pub mod injection;
// The action-map layer. Everything here reads or produces *actions*; none of
// it is on the path from a provider event to `raw_state`, which is why a game
// that reads raw controls can switch the whole group off.
#[cfg(feature = "action-maps")]
pub mod accessibility;
#[cfg(feature = "action-maps")]
pub mod config;
#[cfg(feature = "action-maps")]
pub mod context;
#[cfg(feature = "action-maps")]
pub mod intent_log;
#[cfg(feature = "action-maps")]
pub mod interaction;
#[cfg(feature = "action-maps")]
pub mod mapping;
pub mod plugin;
#[cfg(feature = "action-maps")]
pub mod processor;
// `test-support` implies `action-maps`; the bare-`test` arm has to say so
// too, or `--no-default-features` would compile this against a missing layer.
#[cfg(any(all(test, feature = "action-maps"), feature = "test-support"))]
pub mod provider_conformance;
#[cfg(all(
    feature = "gilrs",
    any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32"
    )
))]
pub mod provider_gilrs;
#[cfg(feature = "action-maps")]
pub mod rebind;
#[cfg(feature = "action-maps")]
pub mod snapshot;

pub use acacia_input_core::{control_path, cursor, hash, pointer, provider, raw, types};

#[cfg(feature = "action-maps")]
pub use context::{
    ContextStack, InputBlocking, InputContext, InputContextDescriptor, InputContextError,
};
pub use control_path::{ActionId, ControlId, ControlPathInterner, DeviceId, MapId};
pub use cursor::{CursorLockMode, CursorMode, CursorState};
#[cfg(feature = "action-maps")]
pub use intent_log::{ActionIntent, IntentLog};
#[cfg(feature = "action-maps")]
pub use interaction::{Interaction, InteractionDescriptor, PressMode};
#[cfg(feature = "action-maps")]
pub use mapping::ActionMapSet;
#[cfg(feature = "action-maps")]
pub use plugin::{ActionEvent, SchemeChangedEvent};
pub use plugin::{InputPlugin, InputPollError, InputResource, InputValueLocation};
pub use provider::{InputProvider, InputProviderRegistry, RawInputEvent};
#[cfg(feature = "action-maps")]
pub use snapshot::{FrameActionState, FrameInput};
pub use types::*;

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/provider/mod.rs"]
mod provider_tests;

/// Ungated: the raw path is the contract a build without `action-maps` keeps.
#[cfg(test)]
#[path = "tests/raw_only/mod.rs"]
mod raw_only_tests;

// ---------------------------------------------------------------------------
// InputSettings (project-level settings for input.acaciadata)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", all(test, feature = "action-maps")))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", all(test, feature = "action-maps")))]
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(
    any(feature = "authoring", all(test, feature = "action-maps")),
    derive(Serialize)
)]
pub struct InputSettings {
    pub default_scheme: Option<String>,
    pub log_capacity: usize,
    /// Raw `[input]` sub-table from the source `.acaciadata` file, if present.
    #[cfg(feature = "action-maps")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_map: Option<Table>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            default_scheme: Some("KeyboardMouse".to_string()),
            log_capacity: 120,
            #[cfg(feature = "action-maps")]
            action_map: None,
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(
    any(feature = "authoring", all(test, feature = "action-maps")),
    derive(Serialize)
)]
#[serde(default)]
struct InputSettingsFields {
    default_scheme: Option<String>,
    log_capacity: usize,
}

impl Default for InputSettingsFields {
    fn default() -> Self {
        let settings = InputSettings::default();
        Self {
            default_scheme: settings.default_scheme,
            log_capacity: settings.log_capacity,
        }
    }
}

impl From<&InputSettings> for InputSettingsFields {
    fn from(settings: &InputSettings) -> Self {
        Self {
            default_scheme: settings.default_scheme.clone(),
            log_capacity: settings.log_capacity,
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

    #[cfg(feature = "action-maps")]
    fn runtime_config(&self) -> Result<Option<crate::config::InputConfig>, SettingsError> {
        self.validate()?;
        let Some(map_table) = self.action_map.as_ref() else {
            return Ok(None);
        };
        let mut config: crate::config::InputConfig =
            acacia_binary::from_value(Value::Table(map_table.clone())).map_err(|error| {
                SettingsError::InvalidValue {
                    field: "input".to_string(),
                    message: crate::config::InputConfigError::from(error).to_string(),
                }
            })?;
        if config.default_scheme.is_none() {
            config.default_scheme.clone_from(&self.default_scheme);
        }
        if config.log_capacity.is_none() {
            config.log_capacity = Some(self.log_capacity);
        }
        Ok(Some(config))
    }
}

impl SettingsProvider for InputSettings {
    const KEY: &'static str = "input";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        if let Some(value) = table.get("default_scheme") {
            let Value::String(scheme) = value else {
                return Err(SettingsError::InvalidValue {
                    field: "default_scheme".to_string(),
                    message: "expected a string".to_string(),
                });
            };
            if scheme.trim().is_empty() {
                return Err(SettingsError::InvalidValue {
                    field: "default_scheme".to_string(),
                    message: "scheme name cannot be empty".to_string(),
                });
            }
        }

        let fields = acacia_binary::from_value::<InputSettingsFields>(Value::Table(table.clone()))
            .map_err(|error| SettingsError::InvalidValue {
                field: "log_capacity".to_string(),
                message: error.to_string(),
            })?;
        if fields.log_capacity == 0 {
            return Err(SettingsError::InvalidValue {
                field: "log_capacity".to_string(),
                message: "must be greater than zero".to_string(),
            });
        }

        // Validated in both configurations so a malformed `[input]` table is
        // rejected identically; only kept when something can consume it.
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
        #[cfg(not(feature = "action-maps"))]
        drop(action_map);

        Ok(Self {
            default_scheme: fields.default_scheme,
            log_capacity: fields.log_capacity,
            #[cfg(feature = "action-maps")]
            action_map,
        })
    }

    #[cfg(not(feature = "action-maps"))]
    fn prepare_apply(
        self,
        _world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
        }))
    }

    #[cfg(feature = "action-maps")]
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

#[cfg(any(feature = "authoring", all(test, feature = "action-maps")))]
impl AuthoringSettingsProvider for InputSettings {
    const DISPLAY_NAME: &'static str = "Input";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let Value::Table(mut table) = acacia_binary::to_value(InputSettingsFields::from(self))?
        else {
            unreachable!("a serialized settings struct is always a table")
        };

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

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/lib/mod.rs"]
mod tests;
