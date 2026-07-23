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
mod tests {
    use super::*;
    use crate::{load_all_settings, App};
    use tempfile::tempdir;

    #[test]
    fn layer_zero_requires_an_explicit_name() {
        let table: Table = toml::from_str("layer_names = \",Gameplay\"\n").unwrap();
        let error = LayerSettings::from_value_table(&table).unwrap_err();
        assert!(error.to_string().contains("layer 0 must have a name"));
    }

    #[test]
    fn layer_names_reject_wrong_types_and_more_than_32_entries() {
        let mut wrong_type = Table::new();
        wrong_type.insert("layer_names".to_string(), Value::Integer(1));
        assert!(LayerSettings::from_value_table(&wrong_type).is_err());

        let mut too_many = Table::new();
        too_many.insert(
            "layer_names".to_string(),
            Value::String(
                (0..33)
                    .map(|index| format!("L{index}"))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        );
        assert!(LayerSettings::from_value_table(&too_many).is_err());
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn collision_matrices_reject_invalid_lengths_types_and_ranges() {
        let key = if cfg!(feature = "dimension-2d") {
            "collision_matrix_2d"
        } else {
            "collision_matrix_3d"
        };
        let mut wrong_length = Table::new();
        wrong_length.insert(key.to_string(), Value::Array(vec![Value::Integer(0); 31]));
        assert!(LayerSettings::from_value_table(&wrong_length).is_err());

        let mut wrong_type = Table::new();
        let mut rows = vec![Value::Integer(0); 32];
        rows[4] = Value::String("mask".to_string());
        wrong_type.insert(key.to_string(), Value::Array(rows));
        assert!(LayerSettings::from_value_table(&wrong_type).is_err());

        let mut negative = Table::new();
        let mut rows = vec![Value::Integer(0); 32];
        rows[4] = Value::Integer(-1);
        negative.insert(key.to_string(), Value::Array(rows));
        assert!(LayerSettings::from_value_table(&negative).is_err());

        let mut overflow = Table::new();
        let mut rows = vec![Value::Integer(0); 32];
        rows[4] = Value::Integer(i64::from(u32::MAX) + 1);
        overflow.insert(key.to_string(), Value::Array(rows));
        assert!(LayerSettings::from_value_table(&overflow).is_err());
    }

    #[test]
    fn loading_layer_settings_applies_runtime_layer_names() {
        let dir = tempdir().unwrap();
        let settings_dir = crate::SettingsScope::Project.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("layers.acaciadata"),
            crate::settings::bake_settings_fixture("layer_names = \"Default,Gameplay,,UI\"\n"),
        )
        .unwrap();

        let mut app = App::new();
        app.register_settings::<LayerSettings>();

        load_all_settings(&mut app.world, dir.path());

        let names = app.world.resource::<LayerNames>();
        assert_eq!(names.get(0), Some("Default"));
        assert_eq!(names.get(1), Some("Gameplay"));
        assert_eq!(names.get(2), None);
        assert_eq!(names.get(3), Some("UI"));
    }

    #[test]
    fn storage_and_serialized_fields_match_selected_dimensions() {
        let settings = LayerSettings::default();
        let table = settings.to_value_table().unwrap();
        let selected_matrix_count = usize::from(cfg!(feature = "dimension-2d"))
            + usize::from(cfg!(feature = "dimension-3d"));

        assert_eq!(
            std::mem::size_of::<LayerSettings>(),
            std::mem::size_of::<String>()
                + selected_matrix_count * std::mem::size_of::<[u32; 32]>()
        );
        assert_eq!(
            table.contains_key("collision_matrix_2d"),
            cfg!(feature = "dimension-2d")
        );
        assert_eq!(
            table.contains_key("collision_matrix_3d"),
            cfg!(feature = "dimension-3d")
        );

        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        assert_eq!(
            std::mem::size_of::<CollisionMatrices>(),
            selected_matrix_count * std::mem::size_of::<[u32; 32]>()
        );
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn missing_matrix_keys_default_to_all_collide() {
        let table: Table = toml::from_str("layer_names = \"Default\"\n").unwrap();
        let settings = LayerSettings::from_value_table(&table).unwrap();
        #[cfg(feature = "dimension-3d")]
        assert_eq!(settings.collision_matrix_3d, [u32::MAX; 32]);
        #[cfg(feature = "dimension-2d")]
        assert_eq!(settings.collision_matrix_2d, [u32::MAX; 32]);
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn matrix_arrays_parse_per_row_masks() {
        // Author a 3D matrix that disables the (0,1) pair (rows 0 and 1 clear
        // each other's bit) and leaves every other row all-ones. The 2D matrix
        // is left absent and must default to all-collide.
        let mut rows_3d = [u32::MAX; 32];
        rows_3d[0] = !(1 << 1);
        rows_3d[1] = !(1 << 0);
        let body = format!(
            "layer_names = \"Default\"\ncollision_matrix_3d = [{}]\n",
            rows_3d
                .iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let table: Table = toml::from_str(&body).unwrap();
        let settings = LayerSettings::from_value_table(&table).unwrap();
        assert_eq!(settings.collision_matrix_3d[0], !(1 << 1));
        assert_eq!(settings.collision_matrix_3d[1], !(1 << 0));
        assert_eq!(settings.collision_matrix_3d[2], u32::MAX);
        #[cfg(feature = "dimension-2d")]
        assert_eq!(settings.collision_matrix_2d, [u32::MAX; 32]);
    }

    #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn matrix_round_trips_through_toml() {
        let mut settings = LayerSettings::default();
        settings.collision_matrix_3d[5] = 0b1010;
        settings.collision_matrix_2d[7] = 0b0101;
        let table = settings.to_value_table().unwrap();
        let restored = LayerSettings::from_value_table(&table).unwrap();
        assert_eq!(restored.collision_matrix_3d, settings.collision_matrix_3d);
        assert_eq!(restored.collision_matrix_2d, settings.collision_matrix_2d);
    }

    #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
    #[test]
    fn prepared_apply_publishes_collision_matrices_bridge() {
        let mut settings = LayerSettings::default();
        settings.collision_matrix_3d[2] = 0b0011;
        settings.collision_matrix_2d[4] = 0b1100;

        let mut app = App::new();
        let apply = settings.prepare_apply(&app.world).unwrap();
        apply(&mut app.world);

        let bridge = app.world.resource::<CollisionMatrices>();
        assert_eq!(bridge.matrix_3d[2], 0b0011);
        assert_eq!(bridge.matrix_2d[4], 0b1100);
        // Untouched rows keep the all-collide default.
        assert_eq!(bridge.matrix_3d[0], u32::MAX);
        assert_eq!(bridge.matrix_2d[0], u32::MAX);
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn loading_layer_settings_publishes_authored_matrices() {
        let dir = tempdir().unwrap();
        let settings_dir = crate::SettingsScope::Project.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        // Disable the (0,1) pair in 3D only.
        let mut rows_3d = [u32::MAX; 32];
        rows_3d[0] = !(1 << 1);
        rows_3d[1] = !(1 << 0);
        let contents = format!(
            "layer_names = \"Default,Gameplay\"\ncollision_matrix_3d = [{}]\n",
            rows_3d
                .iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        std::fs::write(
            settings_dir.join("layers.acaciadata"),
            crate::settings::bake_settings_fixture(&contents),
        )
        .unwrap();

        let mut app = App::new();
        app.register_settings::<LayerSettings>();
        load_all_settings(&mut app.world, dir.path());

        let bridge = app.world.resource::<CollisionMatrices>();
        assert_eq!(bridge.matrix_3d[0] & (1 << 1), 0, "(0,1) disabled in 3D");
        assert_eq!(bridge.matrix_3d[1] & (1 << 0), 0, "(1,0) disabled in 3D");
        #[cfg(feature = "dimension-2d")]
        assert_eq!(bridge.matrix_2d, [u32::MAX; 32]);
    }
}
