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
    pub log_capacity: usize,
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

#[derive(Deserialize)]
#[cfg_attr(
    any(feature = "authoring", all(test, feature = "action-maps")),
    derive(Serialize)
)]
#[serde(default)]
struct InputSettingsFields {
    log_capacity: usize,
}
impl Default for InputSettingsFields {
    fn default() -> Self {
        Self {
            log_capacity: InputSettings::default().log_capacity,
        }
    }
}
impl Resource for InputSettings {}

impl InputSettings {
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
            root.insert(
                acacia_app::settings::SETTINGS_TABLE_ORDER_KEY.into(),
                order.clone(),
            );
        }
        let mut config =
            crate::config::InputConfig::from_value(Value::Table(root)).map_err(|error| {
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
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Self::from_settings_table(table)
    }
    fn from_settings_table(table: &Table) -> Result<Self, SettingsError> {
        if table.contains_key("default_scheme") {
            return Err(SettingsError::InvalidValue {
                field: "default_scheme".into(),
                message: "default_scheme was removed; mark one project scheme default = true"
                    .into(),
            });
        }
        let fields: InputSettingsFields = acacia_binary::from_value(Value::Table(table.clone()))?;
        let input = match table.get("input") {
            None => Some(Table::new()),
            Some(value) => Some(
                value
                    .as_table()
                    .ok_or_else(|| SettingsError::InvalidValue {
                        field: "input".into(),
                        message: "expected a table".into(),
                    })?
                    .clone(),
            ),
        };
        if input
            .as_ref()
            .is_some_and(|input| input.contains_key("maps"))
        {
            return Err(SettingsError::InvalidValue {
                field: "input.maps".into(),
                message: "action maps belong in input assets; remove maps from project settings"
                    .into(),
            });
        }
        if input
            .as_ref()
            .is_some_and(|input| input.contains_key("default_scheme"))
        {
            return Err(SettingsError::InvalidValue {
                field: "default_scheme".into(),
                message: "default_scheme was removed; mark one project scheme default = true"
                    .into(),
            });
        }
        #[cfg(not(feature = "action-maps"))]
        drop(input);
        let settings = Self {
            log_capacity: fields.log_capacity,
            #[cfg(feature = "action-maps")]
            action_map: input,
            table_order: table
                .get(acacia_app::settings::SETTINGS_TABLE_ORDER_KEY)
                .cloned(),
        };
        settings.validate()?;
        #[cfg(feature = "action-maps")]
        settings.runtime_config()?;
        Ok(settings)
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
        if self.action_map.is_none() {
            self.validate()?;
            return Ok(Box::new(move |world| {
                world.insert_resource(self);
            }));
        }
        let config = self.runtime_config()?;
        let resource = world
            .get_resource::<crate::plugin::InputResource>()
            .ok_or_else(|| SettingsError::InvalidValue {
                field: "input".into(),
                message: "InputResource is not installed".into(),
            })?;
        let prepared = resource.prepare_reload_config(&config).map_err(|error| {
            SettingsError::InvalidValue {
                field: "input".into(),
                message: error.to_string(),
            }
        })?;
        Ok(Box::new(move |world| {
            world
                .resource_mut::<crate::plugin::InputResource>()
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
        let mut table = Table::from([(
            "log_capacity".into(),
            Value::Integer(self.log_capacity as i64),
        )]);
        if let Some(map) = &self.action_map {
            table.insert("input".into(), Value::Table(map.clone()));
        }
        if let Some(order) = &self.table_order {
            table.insert(
                acacia_app::settings::SETTINGS_TABLE_ORDER_KEY.into(),
                order.clone(),
            );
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
