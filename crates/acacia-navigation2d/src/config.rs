#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{SettingsError, SettingsProvider};
use acacia_binary::{Table, Value, from_value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::bake::NavMeshBakeSettings2D;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
pub struct NavigationConfig2D {
    pub auto_bake: bool,
    pub obstacle_layers: u32,
    pub bake: NavMeshBakeSettings2D,
}

impl Default for NavigationConfig2D {
    fn default() -> Self {
        Self {
            auto_bake: true,
            obstacle_layers: u32::MAX,
            bake: NavMeshBakeSettings2D::default(),
        }
    }
}

impl Resource for NavigationConfig2D {}

impl SettingsProvider for NavigationConfig2D {
    const KEY: &'static str = "navigation2d";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        from_value(Value::Table(table.clone())).map_err(SettingsError::from)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for NavigationConfig2D {
    const DISPLAY_NAME: &'static str = "2D Navigation";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        match acacia_binary::to_value(self)? {
            Value::Table(table) => Ok(table),
            _ => Err(SettingsError::InvalidValue {
                field: "<root>".to_string(),
                message: "NavigationConfig2D must serialize to a value table".to_string(),
            }),
        }
    }
}

#[cfg(test)]
#[path = "tests/config.rs"]
mod tests;
