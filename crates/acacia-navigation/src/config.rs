//! Project-level navigation configuration loaded from `acacia.toml`
//! (`[navigation]` table). Mirrors the layout documented in spec section 9.

#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{SettingsError, SettingsProvider};
#[cfg(any(feature = "authoring", test))]
use acacia_binary::to_value;
use acacia_binary::{from_value, Table, Value};
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::agent_type::AgentType;
use crate::area::NavMeshArea;
use crate::bake::NavMeshBakeSettings;

/// Bake defaults shared by all agent types. Mirrors `[navigation.bake]` in
/// `acacia.toml`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct NavigationBakeDefaults {
    /// Voxel cell size (horizontal).
    pub cell_size: f32,
    /// Voxel cell height (vertical).
    pub cell_height: f32,
    /// Minimum region area in voxel cells.
    pub min_region_area: u32,
    /// Merge threshold for small regions.
    pub merge_region_area: u32,
    /// Maximum edge length in the polygon mesh.
    pub max_edge_length: f32,
    /// Maximum simplification error during contour tracing.
    pub max_simplification_error: f32,
}

impl Default for NavigationBakeDefaults {
    fn default() -> Self {
        let s = NavMeshBakeSettings::default();
        Self {
            cell_size: s.cell_size,
            cell_height: s.cell_height,
            min_region_area: s.min_region_area,
            merge_region_area: s.merge_region_area,
            max_edge_length: s.max_edge_length,
            max_simplification_error: s.max_simplification_error,
        }
    }
}

impl NavigationBakeDefaults {
    /// Project these defaults onto a full [`NavMeshBakeSettings`] value.
    /// Fields outside the project defaults retain their built-in values.
    pub fn to_bake_settings(&self) -> NavMeshBakeSettings {
        let base = NavMeshBakeSettings::default();
        NavMeshBakeSettings {
            cell_size: self.cell_size,
            cell_height: self.cell_height,
            min_region_area: self.min_region_area,
            merge_region_area: self.merge_region_area,
            max_edge_length: self.max_edge_length,
            max_simplification_error: self.max_simplification_error,
            ..base
        }
    }
}

/// RVO defaults shared by all agents. Mirrors `[navigation.avoidance]` in
/// `acacia.toml`.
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

/// Navigation configuration parsed from `acacia.toml` `[navigation]` table.
/// Registered as a [`SettingsProvider`] so the engine settings pipeline can
/// load and save it.
#[derive(Clone, Debug, PartialEq, Default, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct NavigationConfig {
    /// Project-defined agent types.
    #[serde(default)]
    pub agent_types: Vec<AgentType>,
    /// User-defined area types (indices 3-63).
    #[serde(default)]
    pub areas: Vec<NavMeshArea>,
    /// Default bake settings applied when a surface does not override them.
    #[serde(default)]
    pub bake: NavigationBakeDefaults,
    /// Default RVO parameters.
    #[serde(default)]
    pub avoidance: NavigationAvoidanceDefaults,
}

impl Resource for NavigationConfig {}

impl SettingsProvider for NavigationConfig {
    const KEY: &'static str = "navigation";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        from_value(Value::Table(table.clone())).map_err(SettingsError::from)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for NavigationConfig {
    const DISPLAY_NAME: &'static str = "Navigation";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let value = to_value(self)?;
        match value {
            Value::Table(table) => Ok(table),
            _ => Err(SettingsError::InvalidValue {
                field: "<root>".to_string(),
                message: "NavigationConfig must serialize to a value table".to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_navigation_config_serializes_round_trip() {
        let config = NavigationConfig::default();
        let table = config.to_value_table().expect("serialize");
        let restored = NavigationConfig::from_value_table(&table).expect("deserialize");
        assert_eq!(config, restored);
    }
}
