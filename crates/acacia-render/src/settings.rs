#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::camera_source::CameraSourceKind;

/// Project-level graphics settings that select default renderers by camera source.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct RenderPipelineSettings {
    pub default_camera3d_renderer: String,
    pub default_camera2d_renderer: String,
}

impl RenderPipelineSettings {
    pub const ASSET_TYPE: &'static str = "AcaciaRenderPipelineAsset";

    fn string_field(table: &Table, key: &str) -> Result<String, SettingsError> {
        match table.get(key) {
            None => Ok(String::new()),
            Some(value) => {
                value
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| SettingsError::InvalidValue {
                        field: key.to_string(),
                        message: "expected a string".to_string(),
                    })
            }
        }
    }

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

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        if let Some(value) = table.get("type") {
            let asset_type = value.as_str().ok_or_else(|| SettingsError::InvalidValue {
                field: "type".to_string(),
                message: "expected a string".to_string(),
            })?;
            if asset_type != Self::ASSET_TYPE {
                return Err(SettingsError::InvalidValue {
                    field: "type".to_string(),
                    message: format!("expected '{}', found '{asset_type}'", Self::ASSET_TYPE),
                });
            }
        }
        Ok(Self {
            default_camera3d_renderer: Self::string_field(table, "default_camera3d_renderer")?,
            default_camera2d_renderer: Self::string_field(table, "default_camera2d_renderer")?,
        })
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for RenderPipelineSettings {
    const DISPLAY_NAME: &'static str = "Graphics";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert(
            "type".to_string(),
            Value::String(Self::ASSET_TYPE.to_string()),
        );
        table.insert(
            "default_camera3d_renderer".to_string(),
            Value::String(self.default_camera3d_renderer.clone()),
        );
        table.insert(
            "default_camera2d_renderer".to_string(),
            Value::String(self.default_camera2d_renderer.clone()),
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
        let table: Table = toml::from_str("type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"renderer-3d\"\ndefault_camera2d_renderer = \"renderer-2d\"")
            .unwrap();
        let settings = RenderPipelineSettings::from_value_table(&table).unwrap();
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

        let serialized = settings.to_value_table().unwrap();
        assert_eq!(
            serialized.get("type").and_then(Value::as_str),
            Some(RenderPipelineSettings::ASSET_TYPE)
        );
        assert_eq!(
            serialized
                .get("default_camera3d_renderer")
                .and_then(Value::as_str),
            Some("renderer-3d")
        );
        assert_eq!(
            serialized
                .get("default_camera2d_renderer")
                .and_then(Value::as_str),
            Some("renderer-2d")
        );
    }

    #[test]
    fn render_pipeline_settings_reject_malformed_present_fields() {
        let mut wrong_renderer_type = Table::new();
        wrong_renderer_type.insert("default_camera3d_renderer".to_string(), Value::Integer(1));
        assert!(RenderPipelineSettings::from_value_table(&wrong_renderer_type).is_err());

        let mut wrong_asset_type = Table::new();
        wrong_asset_type.insert(
            "type".to_string(),
            Value::String("OtherSettings".to_string()),
        );
        assert!(RenderPipelineSettings::from_value_table(&wrong_asset_type).is_err());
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
