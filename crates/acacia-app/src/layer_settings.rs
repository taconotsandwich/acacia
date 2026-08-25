#[cfg(any(feature = "authoring", test))]
use alloc::vec;
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::tags::LayerNames;
use acacia_ecs::Resource;

#[cfg(any(feature = "authoring", test))]
use crate::settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use crate::settings::{PreparedSettingsApply, SettingsError, SettingsProvider};

#[derive(Debug, Clone, PartialEq)]
pub struct LayerSettings {
    pub layer_names: String,
    #[cfg(feature = "dimension-3d")]
    pub collision_matrix_3d: [u32; 32],
    #[cfg(feature = "dimension-2d")]
    pub collision_matrix_2d: [u32; 32],
}

impl LayerSettings {
    pub const DEFAULT_LAYER_NAMES: &'static str = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";

    fn names_from_table(table: &Table) -> Result<String, SettingsError> {
        let raw = match table.get("layer_names") {
            None => Self::DEFAULT_LAYER_NAMES,
            Some(value) => value.as_str().ok_or_else(|| SettingsError::InvalidValue {
                field: "layer_names".to_string(),
                message: "expected a string".to_string(),
            })?,
        };
        let mut names = raw.split(',').map(str::trim).collect::<Vec<_>>();
        if names.len() > 32 {
            return Err(SettingsError::InvalidValue {
                field: "layer_names".to_string(),
                message: format!("expected at most 32 names, found {}", names.len()),
            });
        }
        if names.first().is_none_or(|name| name.is_empty()) {
            return Err(SettingsError::InvalidValue {
                field: "layer_names".to_string(),
                message: "layer 0 must have a name".to_string(),
            });
        }
        names.resize(32, "");
        Ok(names.join(","))
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn matrix_from_table(table: &Table, key: &str) -> Result<[u32; 32], SettingsError> {
        let Some(value) = table.get(key) else {
            return Ok([u32::MAX; 32]);
        };
        let values = value
            .as_array()
            .ok_or_else(|| SettingsError::InvalidValue {
                field: key.to_string(),
                message: "expected an array of 32 unsigned integers".to_string(),
            })?;
        if values.len() != 32 {
            return Err(SettingsError::InvalidValue {
                field: key.to_string(),
                message: format!("expected 32 rows, found {}", values.len()),
            });
        }
        let mut matrix = [0; 32];
        for (index, value) in values.iter().enumerate() {
            let raw = value
                .as_integer()
                .ok_or_else(|| SettingsError::InvalidValue {
                    field: format!("{key}[{index}]"),
                    message: "expected an unsigned integer".to_string(),
                })?;
            matrix[index] = u32::try_from(raw).map_err(|_| SettingsError::InvalidValue {
                field: format!("{key}[{index}]"),
                message: format!("{raw} is outside the u32 range"),
            })?;
        }
        Ok(matrix)
    }

    #[cfg(all(
        any(feature = "authoring", test),
        any(feature = "dimension-2d", feature = "dimension-3d")
    ))]
    fn matrix_to_value(matrix: &[u32; 32]) -> Value {
        Value::Array(
            matrix
                .iter()
                .map(|&mask| Value::Integer(mask as i64))
                .collect(),
        )
    }
}

impl Default for LayerSettings {
    fn default() -> Self {
        Self {
            layer_names: Self::DEFAULT_LAYER_NAMES.to_string(),
            #[cfg(feature = "dimension-3d")]
            collision_matrix_3d: [u32::MAX; 32],
            #[cfg(feature = "dimension-2d")]
            collision_matrix_2d: [u32::MAX; 32],
        }
    }
}

impl Resource for LayerSettings {}

impl SettingsProvider for LayerSettings {
    const KEY: &'static str = "layers";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Ok(Self {
            layer_names: Self::names_from_table(table)?,
            #[cfg(feature = "dimension-3d")]
            collision_matrix_3d: Self::matrix_from_table(table, "collision_matrix_3d")?,
            #[cfg(feature = "dimension-2d")]
            collision_matrix_2d: Self::matrix_from_table(table, "collision_matrix_2d")?,
        })
    }

    fn prepare_apply(
        self,
        _world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        let names = LayerNames::from_csv(&self.layer_names);
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let matrices = {
            let mut matrices = CollisionMatrices::default();
            #[cfg(feature = "dimension-3d")]
            {
                matrices.matrix_3d = self.collision_matrix_3d;
            }
            #[cfg(feature = "dimension-2d")]
            {
                matrices.matrix_2d = self.collision_matrix_2d;
            }
            matrices
        };
        Ok(Box::new(move |world| {
            world.insert_resource(names);
            #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
            world.insert_resource(matrices);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for LayerSettings {
    const DISPLAY_NAME: &'static str = "Layers";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert(
            "layer_names".to_string(),
            Value::String(self.layer_names.clone()),
        );
        #[cfg(feature = "dimension-3d")]
        table.insert(
            "collision_matrix_3d".to_string(),
            Self::matrix_to_value(&self.collision_matrix_3d),
        );
        #[cfg(feature = "dimension-2d")]
        table.insert(
            "collision_matrix_2d".to_string(),
            Self::matrix_to_value(&self.collision_matrix_2d),
        );
        Ok(table)
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Layers".to_string(),
                fields: vec![SettingsFieldDef {
                    key: "layer_names".to_string(),
                    label: "Layer Names".to_string(),
                    field_type: SettingsFieldType::String,
                    tooltip: Some("Comma-separated list of up to 32 layer names.".to_string()),
                    range: None,
                    variants: None,
                }],
            }],
        }
    }
}

#[cfg(test)]
#[path = "tests/layer_settings/mod.rs"]
mod tests;
