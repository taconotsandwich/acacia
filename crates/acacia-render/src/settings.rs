#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema,
    SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{Resource, World};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::camera_source::CameraSourceKind;
use crate::config::{
    render_target_settings_from_config, renderer_integer, renderer_number, RenderTargetConfig,
};
use crate::target_settings::RenderTargetSettings;

const HDR_FORMAT_TOKENS: [&str; 3] = ["rgba16_float", "rgba32_float", "rg11b10_ufloat"];
const LDR_FORMAT_TOKENS: [&str; 4] = [
    "rgba8_unorm_srgb",
    "bgra8_unorm_srgb",
    "rgba8_unorm",
    "bgra8_unorm",
];
const DEPTH_FORMAT_TOKENS: [&str; 3] = ["depth32_float", "depth24_plus", "depth24_plus_stencil8"];

/// Project-level graphics settings for default renderers and the global render target.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct RenderPipelineSettings {
    pub default_camera3d_renderer: String,
    pub default_camera2d_renderer: String,
    #[serde(default)]
    pub render_target: RenderTargetConfig,
}

fn invalid_value(field: &str, message: impl Into<String>) -> SettingsError {
    SettingsError::InvalidValue {
        field: field.to_string(),
        message: message.into(),
    }
}

fn compile_render_target(table: &Table) -> Result<RenderTargetConfig, SettingsError> {
    let render_scale = renderer_number(table, "render_scale", 1.0)
        .map_err(|message| invalid_value("render_scale", message))?;
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err(invalid_value(
            "render_scale",
            "render pipeline render_scale must be finite and greater than zero",
        ));
    }
    let sample_count = u32::try_from(
        renderer_integer(table, "sample_count", 1)
            .map_err(|message| invalid_value("sample_count", message))?,
    )
    .map_err(|_| {
        invalid_value(
            "sample_count",
            "render pipeline sample_count must be 1, 2, 4, or 8",
        )
    })?;
    if !matches!(sample_count, 1 | 2 | 4 | 8) {
        return Err(invalid_value(
            "sample_count",
            format!("render pipeline sample_count must be 1, 2, 4, or 8, got {sample_count}"),
        ));
    }
    Ok(RenderTargetConfig {
        render_scale: Some(render_scale),
        hdr_format: Some(enum_token(table, "hdr_format", &HDR_FORMAT_TOKENS)?),
        ldr_format: Some(enum_token(table, "ldr_format", &LDR_FORMAT_TOKENS)?),
        depth_format: Some(enum_token(table, "depth_format", &DEPTH_FORMAT_TOKENS)?),
        sample_count: Some(sample_count),
    })
}

fn enum_token(table: &Table, key: &str, tokens: &[&str]) -> Result<String, SettingsError> {
    let index = usize::try_from(
        renderer_integer(table, key, 0).map_err(|message| invalid_value(key, message))?,
    )
    .map_err(|_| {
        invalid_value(
            key,
            format!("render pipeline {key} has an invalid negative value"),
        )
    })?;
    tokens
        .get(index)
        .map(|token| (*token).to_string())
        .ok_or_else(|| {
            invalid_value(
                key,
                format!("render pipeline {key} has unsupported value {index}"),
            )
        })
}

fn resolved_render_target(
    config: &RenderTargetConfig,
) -> Result<RenderTargetSettings, SettingsError> {
    render_target_settings_from_config(config)
        .map_err(|message| invalid_value("render_target", message))
}

#[cfg(any(feature = "authoring", test))]
fn enum_ordinal(value: Option<&str>, key: &str, tokens: &[&str]) -> Result<i64, SettingsError> {
    let Some(value) = value else {
        return Ok(0);
    };
    tokens
        .iter()
        .position(|token| *token == value)
        .map(|index| index as i64)
        .ok_or_else(|| {
            invalid_value(
                key,
                format!("render pipeline {key} has unsupported value \"{value}\""),
            )
        })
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
            render_target: compile_render_target(table)?,
        })
    }

    fn prepare_apply(self, _world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let target_settings = resolved_render_target(&self.render_target)?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
            world.insert_resource(target_settings);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for RenderPipelineSettings {
    const DISPLAY_NAME: &'static str = "Graphics";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        resolved_render_target(&self.render_target)?;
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
        table.insert(
            "render_scale".to_string(),
            Value::Float(f64::from(self.render_target.render_scale.unwrap_or(1.0))),
        );
        table.insert(
            "hdr_format".to_string(),
            Value::Integer(enum_ordinal(
                self.render_target.hdr_format.as_deref(),
                "hdr_format",
                &HDR_FORMAT_TOKENS,
            )?),
        );
        table.insert(
            "ldr_format".to_string(),
            Value::Integer(enum_ordinal(
                self.render_target.ldr_format.as_deref(),
                "ldr_format",
                &LDR_FORMAT_TOKENS,
            )?),
        );
        table.insert(
            "depth_format".to_string(),
            Value::Integer(enum_ordinal(
                self.render_target.depth_format.as_deref(),
                "depth_format",
                &DEPTH_FORMAT_TOKENS,
            )?),
        );
        table.insert(
            "sample_count".to_string(),
            Value::Integer(i64::from(self.render_target.sample_count.unwrap_or(1))),
        );
        Ok(table)
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![
                SettingsSection {
                    title: "Camera Renderers".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "default_camera3d_renderer".to_string(),
                            label: "Default Camera3D Renderer".to_string(),
                            field_type: SettingsFieldType::AssetRef {
                                asset_type: Some("AcaciaRendererAsset3D".to_string()),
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
                                asset_type: Some("AcaciaRendererAsset2D".to_string()),
                            },
                            tooltip: Some(
                                "Renderer asset used by Camera2D sources when the 2D compositor is active."
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
                SettingsSection {
                    title: "Render Target".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "render_scale".to_string(),
                            label: "Render Scale".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: None,
                            range: Some(SettingsRange { min: 0.1, max: 4.0 }),
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "hdr_format".to_string(),
                            label: "HDR Format".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: None,
                            range: None,
                            variants: Some(vec![
                                "Rgba16Float".to_string(),
                                "Rgba32Float".to_string(),
                                "Rg11B10Ufloat".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "ldr_format".to_string(),
                            label: "LDR Format".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: None,
                            range: None,
                            variants: Some(vec![
                                "Rgba8UnormSrgb".to_string(),
                                "Bgra8UnormSrgb".to_string(),
                                "Rgba8Unorm".to_string(),
                                "Bgra8Unorm".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "depth_format".to_string(),
                            label: "Depth Format".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: None,
                            range: None,
                            variants: Some(vec![
                                "Depth32Float".to_string(),
                                "Depth24Plus".to_string(),
                                "Depth24PlusStencil8".to_string(),
                            ]),
                        },
                        SettingsFieldDef {
                            key: "sample_count".to_string(),
                            label: "MSAA Samples".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: None,
                            range: None,
                            variants: None,
                        },
                    ],
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureFormat;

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
    fn authored_render_target_round_trips_and_prepared_apply_installs_resource() {
        let table: Table = toml::from_str(
            r#"
type = "AcaciaRenderPipelineAsset"
render_scale = 0.5
hdr_format = 1
ldr_format = 3
depth_format = 1
sample_count = 4
"#,
        )
        .unwrap();
        let settings = RenderPipelineSettings::from_value_table(&table).unwrap();
        assert_eq!(settings.render_target.render_scale, Some(0.5));
        assert_eq!(
            settings.render_target.hdr_format.as_deref(),
            Some("rgba32_float")
        );
        assert_eq!(
            settings.render_target.ldr_format.as_deref(),
            Some("bgra8_unorm")
        );
        assert_eq!(
            settings.render_target.depth_format.as_deref(),
            Some("depth24_plus")
        );
        assert_eq!(settings.render_target.sample_count, Some(4));

        let serialized = settings.to_value_table().unwrap();
        assert_eq!(
            serialized.get("render_scale").and_then(Value::as_float),
            Some(0.5)
        );
        assert_eq!(
            serialized.get("hdr_format").and_then(Value::as_integer),
            Some(1)
        );
        assert_eq!(
            serialized.get("ldr_format").and_then(Value::as_integer),
            Some(3)
        );
        assert_eq!(
            serialized.get("depth_format").and_then(Value::as_integer),
            Some(1)
        );
        assert_eq!(
            serialized.get("sample_count").and_then(Value::as_integer),
            Some(4)
        );
        assert!(!serialized.contains_key("render_target"));

        let round_tripped = RenderPipelineSettings::from_value_table(&serialized).unwrap();
        assert_eq!(round_tripped, settings);
        let expected_settings = round_tripped.clone();
        let mut world = World::new();
        let apply = round_tripped.prepare_apply(&world).unwrap();
        apply(&mut world);

        assert!(world
            .get_resource::<RenderPipelineSettings>()
            .is_some_and(|settings| *settings == expected_settings));
        assert!(world
            .get_resource::<RenderTargetSettings>()
            .is_some_and(|settings| *settings
                == RenderTargetSettings {
                    render_scale: 0.5,
                    hdr_format: TextureFormat::Rgba32Float,
                    ldr_format: TextureFormat::Bgra8Unorm,
                    depth_format: TextureFormat::Depth24Plus,
                    sample_count: 4,
                }));
    }

    #[test]
    fn authored_render_target_rejects_unsupported_sample_count() {
        let table: Table = toml::from_str("sample_count = 3").unwrap();
        let error = RenderPipelineSettings::from_value_table(&table).unwrap_err();

        let SettingsError::InvalidValue { field, message } = error else {
            panic!("unexpected settings error: {error}");
        };
        assert_eq!(field, "sample_count");
        assert!(message.contains("render pipeline sample_count must be 1, 2, 4, or 8"));
    }

    #[test]
    fn render_pipeline_settings_schema_uses_concrete_renderer_asset_refs() {
        let schema = RenderPipelineSettings::schema();
        let field = &schema.sections[0].fields[0];
        assert_eq!(field.key, "default_camera3d_renderer");
        assert_eq!(
            field.field_type,
            SettingsFieldType::AssetRef {
                asset_type: Some("AcaciaRendererAsset3D".to_string())
            }
        );
        let field = &schema.sections[0].fields[1];
        assert_eq!(field.key, "default_camera2d_renderer");
        assert_eq!(
            field.field_type,
            SettingsFieldType::AssetRef {
                asset_type: Some("AcaciaRendererAsset2D".to_string())
            }
        );
    }
}
