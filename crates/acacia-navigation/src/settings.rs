//! Project-level navigation configuration loaded from `<name>.acaprj`
//! (`[navigation]` table).

#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{SettingsError, SettingsProvider};
#[cfg(any(feature = "authoring", test))]
use acacia_binary::to_value;
use acacia_binary::{Table, Value, from_value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::agent_type::AgentType;
use crate::area::NavMeshArea;

/// RVO defaults shared by all agents. Mirrors `[navigation.avoidance]` in
/// `<name>.acaprj`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct NavigationAvoidanceDefaults {
    /// Time horizon for agent-agent avoidance (seconds).
    pub time_horizon: f32,
    /// Time horizon for agent-obstacle avoidance (seconds).
    pub obstacle_time_horizon: f32,
}

impl Default for NavigationAvoidanceDefaults {
    fn default() -> Self {
        Self {
            time_horizon: 1.5,
            obstacle_time_horizon: 0.5,
        }
    }
}

/// Navigation configuration parsed from `<name>.acaprj` `[navigation]` table.
/// Registered as a [`SettingsProvider`] so the engine settings pipeline can
/// load and save it.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct NavigationSettings {
    /// Project-defined agent types.
    #[serde(default)]
    pub agent_types: Vec<AgentType>,
    /// User-defined area types (indices 3-63).
    #[serde(default)]
    pub areas: Vec<NavMeshArea>,
    /// Default RVO parameters.
    #[serde(default)]
    pub avoidance: NavigationAvoidanceDefaults,
}

impl Resource for NavigationSettings {}

impl SettingsProvider for NavigationSettings {
    const KEY: &'static str = "navigation";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        from_value(Value::Table(table.clone())).map_err(SettingsError::from)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for NavigationSettings {
    const DISPLAY_NAME: &'static str = "Navigation";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let value = to_value(self)?;
        match value {
            Value::Table(table) => Ok(table),
            _ => Err(SettingsError::InvalidValue {
                field: "<root>".to_string(),
                message: "NavigationSettings must serialize to a value table".to_string(),
            }),
        }
    }
}

#[cfg(test)]
#[path = "tests/settings/mod.rs"]
mod tests;
