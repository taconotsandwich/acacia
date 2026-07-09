use acacia_app::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsSchema,
    SettingsSection,
};
use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

use crate::camera_source::CameraSourceKind;

/// Project-level graphics settings that select default renderers by camera source.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RenderPipelineSettings {
    pub default_camera3d_renderer: String,
    pub default_camera2d_renderer: String,
}

impl RenderPipelineSettings {
    pub const ASSET_TYPE: &'static str = "AcaciaRenderPipelineAsset";

    pub fn default_renderer_for_source(&self, source: CameraSourceKind) -> &str {
        match source {
            CameraSourceKind::Camera3D => &self.default_camera3d_renderer,
            CameraSourceKind::Camera2D => &self.default_camera2d_renderer,
        }
    }
}

impl Resource for RenderPipelineSettings {}

impl SettingsProvider for RenderPipelineSettings {
    const KEY: &'static str = "render_pipeline";
    const DISPLAY_NAME: &'static str = "Graphics";

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        Ok(Self {
            default_camera3d_renderer: table
                .get("default_camera3d_renderer")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            default_camera2d_renderer: table
                .get("default_camera2d_renderer")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();
        table.insert(
            "type".to_string(),
            toml::Value::String(Self::ASSET_TYPE.to_string()),
        );
        table.insert(
            "default_camera3d_renderer".to_string(),
            toml::Value::String(self.default_camera3d_renderer.clone()),
        );
        table.insert(
            "default_camera2d_renderer".to_string(),
            toml::Value::String(self.default_camera2d_renderer.clone()),
        );
        Ok(table)
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Camera Renderers".to_string(),
                fields: vec![
                    SettingsFieldDef {
                        key: "default_camera3d_renderer".to_string(),
                        label: "Default Camera3D Renderer".to_string(),
                        field_type: SettingsFieldType::AssetRef {
                            asset_type: Some("AcaciaRenderer3DAsset".to_string()),
                        },
                        tooltip: Some(
                            "Renderer asset used by Camera3D sources at project startup."
                                .to_string(),
                        ),
                        range: None,
                        variants: None,
                    },
                    SettingsFieldDef {
                        key: "default_camera2d_renderer".to_string(),
                        label: "Default Camera2D Renderer".to_string(),
                        field_type: SettingsFieldType::AssetRef {
                            asset_type: Some("AcaciaRenderer2DAsset".to_string()),
                        },
                        tooltip: Some(
                            "Renderer asset used by Camera2D sources when the 2D compositor is active."
                                .to_string(),
                        ),
                        range: None,
                        variants: None,
                    },
                ],
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_pipeline_settings_round_trip() {
        let table: toml::Table = "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"renderer-3d\"\ndefault_camera2d_renderer = \"renderer-2d\""
            .parse()
            .unwrap();
        let settings = RenderPipelineSettings::from_toml_table(&table).unwrap();
        assert_eq!(settings.default_camera3d_renderer, "renderer-3d");
        assert_eq!(settings.default_camera2d_renderer, "renderer-2d");
        assert_eq!(
            settings.default_renderer_for_source(CameraSourceKind::Camera3D),
            "renderer-3d"
        );
        assert_eq!(
            settings.default_renderer_for_source(CameraSourceKind::Camera2D),
            "renderer-2d"
        );

        let serialized = settings.to_toml_table().unwrap();
        assert_eq!(
            serialized.get("type").and_then(toml::Value::as_str),
            Some(RenderPipelineSettings::ASSET_TYPE)
        );
        assert_eq!(
            serialized
                .get("default_camera3d_renderer")
                .and_then(toml::Value::as_str),
            Some("renderer-3d")
        );
        assert_eq!(
            serialized
                .get("default_camera2d_renderer")
                .and_then(toml::Value::as_str),
            Some("renderer-2d")
        );
    }

    #[test]
    fn render_pipeline_settings_schema_uses_concrete_renderer_asset_refs() {
        let schema = RenderPipelineSettings::schema();
        let field = &schema.sections[0].fields[0];
        assert_eq!(field.key, "default_camera3d_renderer");
        assert_eq!(
            field.field_type,
            SettingsFieldType::AssetRef {
                asset_type: Some("AcaciaRenderer3DAsset".to_string())
            }
        );
        let field = &schema.sections[0].fields[1];
        assert_eq!(field.key, "default_camera2d_renderer");
        assert_eq!(
            field.field_type,
            SettingsFieldType::AssetRef {
                asset_type: Some("AcaciaRenderer2DAsset".to_string())
            }
        );
    }
}
