use acacia_binary::{Table, Value};
use acacia_ecs::tags::{CollisionMatrices, LayerNames};
use acacia_ecs::Resource;

use crate::settings::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsSchema,
    SettingsSection,
};

#[derive(Debug, Clone, PartialEq)]
pub struct LayerSettings {
    pub layer_names: String,
    pub collision_matrix_3d: [u32; 32],
    pub collision_matrix_2d: [u32; 32],
}

impl LayerSettings {
    pub const DEFAULT_LAYER_NAMES: &'static str = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";

    fn matrix_from_table(table: &Table, key: &str) -> [u32; 32] {
        let mut matrix = [u32::MAX; 32];
        let Some(values) = table.get(key).and_then(Value::as_array) else {
            return matrix;
        };

        for (index, value) in values.iter().take(32).enumerate() {
            if let Some(mask) = value.as_integer() {
                matrix[index] = mask.clamp(0, u32::MAX as i64) as u32;
            }
        }
        matrix
    }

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
            collision_matrix_3d: [u32::MAX; 32],
            collision_matrix_2d: [u32::MAX; 32],
        }
    }
}

impl Resource for LayerSettings {}

impl SettingsProvider for LayerSettings {
    const KEY: &'static str = "layers";
    const DISPLAY_NAME: &'static str = "Layers";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Ok(Self {
            layer_names: table
                .get("layer_names")
                .and_then(Value::as_str)
                .unwrap_or(Self::DEFAULT_LAYER_NAMES)
                .to_string(),
            collision_matrix_3d: Self::matrix_from_table(table, "collision_matrix_3d"),
            collision_matrix_2d: Self::matrix_from_table(table, "collision_matrix_2d"),
        })
    }

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert(
            "layer_names".to_string(),
            Value::String(self.layer_names.clone()),
        );
        table.insert(
            "collision_matrix_3d".to_string(),
            Self::matrix_to_value(&self.collision_matrix_3d),
        );
        table.insert(
            "collision_matrix_2d".to_string(),
            Self::matrix_to_value(&self.collision_matrix_2d),
        );
        Ok(table)
    }

    fn validated(&self) -> Self {
        let mut names = self
            .layer_names
            .split(',')
            .take(32)
            .map(str::trim)
            .map(str::to_string)
            .collect::<Vec<_>>();
        names.resize_with(32, String::new);
        if names[0].is_empty() {
            names[0] = "Default".to_string();
        }

        Self {
            layer_names: names.join(","),
            collision_matrix_3d: self.collision_matrix_3d,
            collision_matrix_2d: self.collision_matrix_2d,
        }
    }

    fn apply_to_world(&self, world: &mut acacia_ecs::World) {
        world.insert_resource(LayerNames::from_csv(&self.layer_names));
        // Publish the authored collision matrices as a dimension-agnostic
        // bridge resource. Each physics plugin reads this and applies the
        // relevant matrix into its own `CollisionMatrix` / `CollisionMatrix2D`
        // resource on the next world load.
        world.insert_resource(CollisionMatrices {
            matrix_3d: self.collision_matrix_3d,
            matrix_2d: self.collision_matrix_2d,
        });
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
    fn validated_keeps_default_layer_name() {
        let settings = LayerSettings {
            layer_names: ",Gameplay".to_string(),
            ..Default::default()
        }
        .validated();

        let names = LayerNames::from_csv(&settings.layer_names);
        assert_eq!(names.get(0), Some("Default"));
        assert_eq!(names.get(1), Some("Gameplay"));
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
    fn missing_matrix_keys_default_to_all_collide() {
        let table: Table = toml::from_str("layer_names = \"Default\"\n").unwrap();
        let settings = LayerSettings::from_value_table(&table).unwrap();
        assert_eq!(settings.collision_matrix_3d, [u32::MAX; 32]);
        assert_eq!(settings.collision_matrix_2d, [u32::MAX; 32]);
    }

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
        // Absent 2D key falls back to the all-collide default.
        assert_eq!(settings.collision_matrix_2d, [u32::MAX; 32]);
    }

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

    #[test]
    fn apply_to_world_publishes_collision_matrices_bridge() {
        let mut settings = LayerSettings::default();
        settings.collision_matrix_3d[2] = 0b0011;
        settings.collision_matrix_2d[4] = 0b1100;

        let mut app = App::new();
        settings.apply_to_world(&mut app.world);

        let bridge = app.world.resource::<CollisionMatrices>();
        assert_eq!(bridge.matrix_3d[2], 0b0011);
        assert_eq!(bridge.matrix_2d[4], 0b1100);
        // Untouched rows keep the all-collide default.
        assert_eq!(bridge.matrix_3d[0], u32::MAX);
        assert_eq!(bridge.matrix_2d[0], u32::MAX);
    }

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
        // 2D was absent in the file -> all-collide default.
        assert_eq!(bridge.matrix_2d, [u32::MAX; 32]);
    }
}
