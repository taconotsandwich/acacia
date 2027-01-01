#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{SettingsError, SettingsProvider};
use acacia_binary::{Table, Value, from_value};
use acacia_ecs::{PhysicsLayerMask, Resource};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::bake::NavMeshBakeSettings2D;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
pub struct NavigationSettings2D {
    pub auto_bake: bool,
    pub obstacle_layers: PhysicsLayerMask,
    pub bake: NavMeshBakeSettings2D,
}

impl Default for NavigationSettings2D {
    fn default() -> Self {
        Self {
            auto_bake: true,
            obstacle_layers: PhysicsLayerMask::ALL,
            bake: NavMeshBakeSettings2D::default(),
        }
    }
}

impl Resource for NavigationSettings2D {}

impl SettingsProvider for NavigationSettings2D {
    const KEY: &'static str = "navigation2d";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        from_value(Value::Table(table.clone())).map_err(SettingsError::from)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for NavigationSettings2D {
    const DISPLAY_NAME: &'static str = "2D Navigation";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        match acacia_binary::to_value(self)? {
            Value::Table(table) => Ok(table),
            _ => Err(SettingsError::InvalidValue {
                field: "<root>".to_string(),
                message: "NavigationSettings2D must serialize to a value table".to_string(),
            }),
        }
    }
}

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
