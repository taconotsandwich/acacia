//! Voxel-bake configuration loaded from the `[navigation3d]` table.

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

use crate::bake::NavMeshBakeSettings3D;

/// Voxel-bake defaults shared by all 3D agent types.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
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
        Self {
            cell_size: 0.3,
            cell_height: 0.2,
            min_region_area: 8,
            merge_region_area: 20,
            max_edge_length: 12.0,
            max_simplification_error: 1.3,
        }
    }
}

impl NavigationBakeDefaults {
    /// Convert these project defaults into complete 3D bake settings.
    pub fn to_bake_settings(&self) -> NavMeshBakeSettings3D {
        NavMeshBakeSettings3D {
            cell_size: self.cell_size,
            cell_height: self.cell_height,
            min_region_area: self.min_region_area,
            merge_region_area: self.merge_region_area,
            max_edge_length: self.max_edge_length,
            max_simplification_error: self.max_simplification_error,
            max_verts_per_poly: 6,
            detail_sample_distance: 6.0,
            detail_sample_max_error: 1.0,
            bounds: None,
            two_sided_surfaces: false,
        }
    }
}

/// 3D navigation configuration parsed from `[navigation3d]` in `<name>.acaprj`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
pub struct NavigationSettings3D {
    /// Whether the 3D scene bakes automatically on worker threads when its inputs change.
    ///
    /// Which tick an automatic mesh arrives on depends on worker scheduling;
    /// deterministic or rollback games that require the same mesh on the same
    /// tick on every machine should set `auto_bake = false` and call synchronous
    /// `bake_scene`.
    pub auto_bake: bool,
    /// Default voxel-bake settings applied when a surface does not override them.
    pub bake: NavigationBakeDefaults,
}

impl Default for NavigationSettings3D {
    fn default() -> Self {
        Self {
            auto_bake: true,
            bake: NavigationBakeDefaults::default(),
        }
    }
}

impl Resource for NavigationSettings3D {}

impl SettingsProvider for NavigationSettings3D {
    const KEY: &'static str = "navigation3d";
    const TYPE_NAME: Option<&'static str> = None;

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        from_value(Value::Table(table.clone())).map_err(SettingsError::from)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for NavigationSettings3D {
    const DISPLAY_NAME: &'static str = "3D Navigation";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let value = to_value(self)?;
        match value {
            Value::Table(table) => Ok(table),
            _ => Err(SettingsError::InvalidValue {
                field: "<root>".to_string(),
                message: "NavigationSettings3D must serialize to a value table".to_string(),
            }),
        }
    }
}
