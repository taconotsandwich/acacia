use acacia_ecs::tags::LayerNames;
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

    fn matrix_from_table(table: &toml::Table, key: &str) -> [u32; 32] {
        let mut matrix = [u32::MAX; 32];
        let Some(values) = table.get(key).and_then(toml::Value::as_array) else {
            return matrix;
        };

        for (index, value) in values.iter().take(32).enumerate() {
            if let Some(mask) = value.as_integer() {
                matrix[index] = mask.clamp(0, u32::MAX as i64) as u32;
            }
        }
        matrix
    }

    fn matrix_to_value(matrix: &[u32; 32]) -> toml::Value {
        toml::Value::Array(
            matrix
                .iter()
                .map(|&mask| toml::Value::Integer(mask as i64))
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

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        Ok(Self {
            layer_names: table
                .get("layer_names")
                .and_then(toml::Value::as_str)
                .unwrap_or(Self::DEFAULT_LAYER_NAMES)
                .to_string(),
            collision_matrix_3d: Self::matrix_from_table(table, "collision_matrix_3d"),
            collision_matrix_2d: Self::matrix_from_table(table, "collision_matrix_2d"),
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();
        table.insert(
            "layer_names".to_string(),
            toml::Value::String(self.layer_names.clone()),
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
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("layers.acaciadata"),
            "layer_names = \"Default,Gameplay,,UI\"\n",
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
}
