#[cfg(any(feature = "authoring", all(test, feature = "action-maps")))]
use acacia_app::{AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", all(test, feature = "action-maps")))]
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "action-maps")), derive(Serialize))]
pub struct InputSettings {
    log_capacity: usize,
    #[cfg(feature = "action-maps")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) action_map: Option<Table>,
    #[serde(skip)]
    pub(crate) table_order: Option<Value>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            log_capacity: 120,
            #[cfg(feature = "action-maps")]
            action_map: None,
            table_order: None,
        }
    }
}

/// The keys an input settings file defines, besides the table-order metadata.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputSettingsFields {
    log_capacity: Option<usize>,
    input: Option<Value>,
}
impl Resource for InputSettings {}

impl InputSettings {
    pub fn log_capacity(&self) -> usize {
        self.log_capacity
    }

    pub fn set_log_capacity(&mut self, log_capacity: usize) {
        self.log_capacity = log_capacity;
    }

    pub fn with_log_capacity(mut self, log_capacity: usize) -> Self {
        self.log_capacity = log_capacity;
        self
    }

    fn validate(&self) -> Result<(), SettingsError> {
        if self.log_capacity == 0 {
            return Err(SettingsError::InvalidValue {
                field: "log_capacity".into(),
                message: "must be greater than zero".into(),
            });
        }
        i64::try_from(self.log_capacity).map_err(|_| SettingsError::InvalidValue {
            field: "log_capacity".into(),
            message: "value is outside the i64 range".into(),
        })?;
        Ok(())
    }
    #[cfg(feature = "action-maps")]
    fn runtime_config(&self) -> Result<crate::config::InputConfig, SettingsError> {
        self.validate()?;
        let mut root = Table::from([(
            "input".into(),
            Value::Table(self.action_map.clone().unwrap_or_default()),
        )]);
        if let Some(order) = &self.table_order {
            root.insert(acacia_app::settings::SETTINGS_TABLE_ORDER_KEY.into(), order.clone());
        }
        let mut config = crate::config::InputConfig::from_value(Value::Table(root)).map_err(|error| {
            SettingsError::InvalidValue {
                field: "input".into(),
                message: error.to_string(),
            }
        })?;
        if config.log_capacity.is_none() {
            config.log_capacity = Some(self.log_capacity);
        }
        Ok(config)
    }
}

impl SettingsProvider for InputSettings {
    const KEY: &'static str = "input";
    const TYPE_NAME: Option<&'static str> = Some("acacia.input.inputsettings");
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let mut fields = table.clone();
        let table_order = fields.remove(acacia_app::settings::SETTINGS_TABLE_ORDER_KEY);
        let fields: InputSettingsFields = acacia_binary::from_value(Value::Table(fields))?;
        let input = match fields.input {
            None => Table::new(),
            Some(Value::Table(input)) => input,
            Some(_) => {
                return Err(SettingsError::InvalidValue {
                    field: "input".into(),
                    message: "expected a table".into(),
                });
            }
        };
        #[cfg(not(feature = "action-maps"))]
        acacia_binary::from_value::<crate::project_input::ProjectInput>(Value::Table(input)).map_err(|error| {
            SettingsError::InvalidValue {
                field: "input".into(),
                message: error.to_string(),
            }
        })?;
        let settings = Self {
            log_capacity: fields.log_capacity.unwrap_or(Self::default().log_capacity),
            #[cfg(feature = "action-maps")]
            action_map: Some(input),
            table_order,
        };
        settings.validate()?;
        #[cfg(feature = "action-maps")]
        settings.runtime_config()?;
        Ok(settings)
    }
    /// Keeps the authored key order, which decides the order of the control
    /// schemes.
    fn from_settings_table(table: &Table) -> Result<Self, SettingsError> {
        let mut fields = table.clone();
        acacia_app::settings::take_settings_type(&mut fields, Self::TYPE_NAME)?;
        Self::from_value_table(&fields)
    }
    #[cfg(not(feature = "action-maps"))]
    fn prepare_apply(self, _world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
        }))
    }
    #[cfg(feature = "action-maps")]
    fn prepare_apply(self, world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        if self.action_map.is_none() {
            self.validate()?;
            return Ok(Box::new(move |world| {
                world.insert_resource(self);
            }));
        }
        let config = self.runtime_config()?;
        let resource = world
            .get_resource::<crate::Input>()
            .ok_or_else(|| SettingsError::InvalidValue {
                field: "input".into(),
                message: "Input is not installed".into(),
            })?;
        let prepared = crate::engine::InputState::of(&resource)
            .prepare_reload_config(&config)
            .map_err(|error| SettingsError::InvalidValue {
                field: "input".into(),
                message: error.to_string(),
            })?;
        Ok(Box::new(move |world| {
            crate::engine::InputState::of_mut(&mut world.resource_mut::<crate::Input>())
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
        let mut table = Table::from([("log_capacity".into(), Value::Integer(self.log_capacity as i64))]);
        if let Some(map) = &self.action_map {
            table.insert("input".into(), Value::Table(map.clone()));
        }
        if let Some(order) = &self.table_order {
            table.insert(acacia_app::settings::SETTINGS_TABLE_ORDER_KEY.into(), order.clone());
        }
        Ok(table)
    }
    fn has_companion() -> bool {
        true
    }
    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "General".into(),
                fields: vec![SettingsFieldDef {
                    key: "log_capacity".into(),
                    label: "Log Capacity".into(),
                    field_type: SettingsFieldType::Int,
                    tooltip: Some("Number of input events to keep in the debug log".into()),
                    range: None,
                    variants: None,
                }],
            }],
        }
    }
}

#[cfg(all(test, not(feature = "action-maps")))]
#[path = "tests/settings_raw.rs"]
mod raw_tests;
