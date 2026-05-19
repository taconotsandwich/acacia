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
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            default_scheme: Some("KeyboardMouse".to_string()),
            log_capacity: 120,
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

        Ok(Self {
            default_scheme,
            log_capacity,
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
