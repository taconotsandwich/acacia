#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{Resource, World};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::camera::ExposureMode;
use crate::camera_source::CameraSourceKind;
use crate::color_vision::{ColorVisionDeficiency, ColorVisionFilter, ColorVisionMode};
use crate::config::{
    DepthRenderTargetFormat, HdrRenderTargetFormat, LdrRenderTargetFormat, RenderTargetConfig,
    render_target_settings_from_config, renderer_integer, renderer_number,
};
use crate::pipeline::CameraRenderers;
use crate::target_settings::RenderTargetSettings;

mod quality_level;
pub use quality_level::AcaciaRenderQualityLevel;

const EXPOSURE_MODE_KEY: &str = "default_camera3d_exposure_mode";
const QUALITY_LEVELS_KEY: &str = "quality_levels";
const COLOR_VISION_DEFICIENCY_KEY: &str = "color_vision_deficiency";
const COLOR_VISION_MODE_KEY: &str = "color_vision_mode";
const COLOR_VISION_STRENGTH_KEY: &str = "color_vision_strength";

/// Project-level graphics settings for default renderers and the global render target.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct AcaciaRenderPipelineAsset {
    pub default_camera3d_renderer: String,
    pub default_camera2d_renderer: String,
    /// The exposure mode of each `Camera3D` that names none. A settings file
    /// without one leaves those cameras Fixed.
    #[serde(default)]
    pub default_camera3d_exposure_mode: ExposureMode,
    #[serde(default)]
    pub render_target: RenderTargetConfig,
    /// The levels a game draws at in place of these settings, lowest first.
    /// Without any it always draws with these.
    #[serde(default)]
    pub quality_levels: Vec<AcaciaRenderQualityLevel>,
    /// The color vision filter a game draws with where the world's
    /// `ColorVision` leaves an option unset. A settings file stores it under
    /// three keys of its own, which `from_value_table` and `to_value_table`
    /// read and write.
    #[serde(skip)]
    pub color_vision: ColorVisionFilter,
}

fn invalid_value(field: &str, message: impl Into<String>) -> SettingsError {
    SettingsError::InvalidValue {
        field: field.to_string(),
        message: message.into(),
    }
}

fn render_scale(table: &Table) -> Result<f32, SettingsError> {
    let render_scale = renderer_number(table, "render_scale", 1.0)
        .map_err(|error| invalid_value("render_scale", error.to_string()))?;
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err(invalid_value(
            "render_scale",
            "render pipeline render_scale must be finite and greater than zero",
        ));
    }
    Ok(render_scale)
}

fn sample_count(table: &Table) -> Result<u32, SettingsError> {
    let sample_count = u32::try_from(
        renderer_integer(table, "sample_count", 1).map_err(|error| invalid_value("sample_count", error.to_string()))?,
    )
    .map_err(|_| invalid_value("sample_count", "render pipeline sample_count must be 1, 2, 4, or 8"))?;
    if !matches!(sample_count, 1 | 2 | 4 | 8) {
        return Err(invalid_value(
            "sample_count",
            format!("render pipeline sample_count must be 1, 2, 4, or 8, got {sample_count}"),
        ));
    }
    Ok(sample_count)
}

fn compile_render_target(table: &Table) -> Result<RenderTargetConfig, SettingsError> {
    Ok(RenderTargetConfig {
        render_scale: Some(render_scale(table)?),
        hdr_format: Some(enum_from_table(table, "hdr_format", &HdrRenderTargetFormat::ALL)?),
        ldr_format: Some(enum_from_table(table, "ldr_format", &LdrRenderTargetFormat::ALL)?),
        depth_format: Some(enum_from_table(table, "depth_format", &DepthRenderTargetFormat::ALL)?),
        sample_count: Some(sample_count(table)?),
    })
}

/// The quality levels saved as an array of tables, one per level.
fn quality_levels(table: &Table) -> Result<Vec<AcaciaRenderQualityLevel>, SettingsError> {
    let Some(value) = table.get(QUALITY_LEVELS_KEY) else {
        return Ok(Vec::new());
    };
    let levels = value
        .as_array()
        .ok_or_else(|| invalid_value(QUALITY_LEVELS_KEY, "expected an array of quality level tables"))?;
    levels
        .iter()
        .enumerate()
        .map(|(index, level)| {
            let field = format!("{QUALITY_LEVELS_KEY}[{index}]");
            let level = level
                .as_table()
                .ok_or_else(|| invalid_value(&field, "expected a quality level table"))?;
            AcaciaRenderQualityLevel::from_table(level, &field)
        })
        .collect()
}

fn enum_from_table<T: Copy>(table: &Table, key: &'static str, variants: &[T]) -> Result<T, SettingsError> {
    let index =
        usize::try_from(renderer_integer(table, key, 0).map_err(|error| invalid_value(key, error.to_string()))?)
            .map_err(|_| invalid_value(key, format!("render pipeline {key} has an invalid negative value")))?;
    variants
        .get(index)
        .copied()
        .ok_or_else(|| invalid_value(key, format!("render pipeline {key} has unsupported value {index}")))
}

/// The color vision filter a settings file stores as the indices of its
/// deficiency and mode and its strength; a file without them starts with
/// the filter off.
fn color_vision(table: &Table) -> Result<ColorVisionFilter, SettingsError> {
    let strength = renderer_number(table, COLOR_VISION_STRENGTH_KEY, 1.0)
        .map_err(|error| invalid_value(COLOR_VISION_STRENGTH_KEY, error.to_string()))?;
    if !(0.0..=1.0).contains(&strength) {
        return Err(invalid_value(
            COLOR_VISION_STRENGTH_KEY,
            format!("render pipeline {COLOR_VISION_STRENGTH_KEY} must be from 0 to 1, got {strength}"),
        ));
    }
    Ok(ColorVisionFilter {
        deficiency: enum_from_table(table, COLOR_VISION_DEFICIENCY_KEY, &ColorVisionDeficiency::ALL)?,
        mode: enum_from_table(table, COLOR_VISION_MODE_KEY, &ColorVisionMode::ALL)?,
        strength,
    })
}

/// The exposure mode a settings file stores as its index in
/// [`ExposureMode::ALL`].
fn exposure_mode(table: &Table) -> Result<ExposureMode, SettingsError> {
    let ordinal = renderer_integer(table, EXPOSURE_MODE_KEY, 0)
        .map_err(|error| invalid_value(EXPOSURE_MODE_KEY, error.to_string()))?;
    usize::try_from(ordinal)
        .ok()
        .and_then(|index| ExposureMode::ALL.get(index).copied())
        .ok_or_else(|| {
            invalid_value(
                EXPOSURE_MODE_KEY,
                format!("render pipeline {EXPOSURE_MODE_KEY} has unsupported value {ordinal}"),
            )
        })
}

#[cfg(any(feature = "authoring", test))]
fn exposure_mode_ordinal(mode: ExposureMode) -> i64 {
    ExposureMode::ALL
        .iter()
        .position(|candidate| *candidate == mode)
        .map_or(0, |index| index as i64)
}

fn resolved_render_target(config: &RenderTargetConfig) -> Result<RenderTargetSettings, SettingsError> {
    render_target_settings_from_config(config).map_err(|error| invalid_value("render_target", error.to_string()))
}

#[cfg(any(feature = "authoring", test))]
fn enum_ordinal<T: Copy + Eq>(value: Option<T>, variants: &[T]) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    variants
        .iter()
        .position(|candidate| *candidate == value)
        .map_or(0, |index| index as i64)
}

impl AcaciaRenderPipelineAsset {
    fn string_field(table: &Table, key: &str) -> Result<String, SettingsError> {
        match table.get(key) {
            None => Ok(String::new()),
            Some(value) => value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| SettingsError::InvalidValue {
                    field: key.to_string(),
                    message: "expected a string".to_string(),
                }),
        }
    }

    pub fn default_renderer_for_source(&self, source: CameraSourceKind) -> &str {
        match source {
            CameraSourceKind::Camera3D => &self.default_camera3d_renderer,
            CameraSourceKind::Camera2D => &self.default_camera2d_renderer,
        }
    }

    /// The render target at quality `level`, or at these settings' own when
    /// `level` is `None` or names no level.
    pub(crate) fn render_target_at(&self, level: Option<usize>) -> RenderTargetConfig {
        match level.and_then(|level| self.quality_levels.get(level)) {
            Some(level) => level.render_target_over(&self.render_target),
            None => self.render_target.clone(),
        }
    }
}

impl Resource for AcaciaRenderPipelineAsset {}

impl SettingsProvider for AcaciaRenderPipelineAsset {
    const KEY: &'static str = "render_pipeline";
    const TYPE_NAME: Option<&'static str> = Some("acacia.render.renderpipeline");

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Ok(Self {
            default_camera3d_renderer: Self::string_field(table, "default_camera3d_renderer")?,
            default_camera2d_renderer: Self::string_field(table, "default_camera2d_renderer")?,
            default_camera3d_exposure_mode: exposure_mode(table)?,
            render_target: compile_render_target(table)?,
            quality_levels: quality_levels(table)?,
            color_vision: color_vision(table)?,
        })
    }

    /// The render target settings are those of the quality level the camera
    /// renderers were last assembled at, with the world's `Graphics`
    /// options laid over them.
    fn prepare_apply(self, world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        for level in 0..self.quality_levels.len() {
            resolved_render_target(&self.render_target_at(Some(level)))?;
        }
        let level = world
            .get_resource::<CameraRenderers>()
            .and_then(|renderers| renderers.assembled_quality_level());
        let target = crate::graphics::with_graphics_options(world, self.render_target_at(level));
        let target_settings = resolved_render_target(&target)?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
            world.insert_resource(target_settings);
            crate::target_settings::fit_render_target_to_device(world);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for AcaciaRenderPipelineAsset {
    const DISPLAY_NAME: &'static str = "Graphics";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        resolved_render_target(&self.render_target)?;
        let mut table = Table::new();
        table.insert(
            "default_camera3d_renderer".to_string(),
            Value::String(self.default_camera3d_renderer.clone()),
        );
        table.insert(
            "default_camera2d_renderer".to_string(),
            Value::String(self.default_camera2d_renderer.clone()),
        );
        table.insert(
            EXPOSURE_MODE_KEY.to_string(),
            Value::Integer(exposure_mode_ordinal(self.default_camera3d_exposure_mode)),
        );
        table.insert(
            "render_scale".to_string(),
            Value::Float(f64::from(self.render_target.render_scale.unwrap_or(1.0))),
        );
        table.insert(
            "hdr_format".to_string(),
            Value::Integer(enum_ordinal(self.render_target.hdr_format, &HdrRenderTargetFormat::ALL)),
        );
        table.insert(
            "ldr_format".to_string(),
            Value::Integer(enum_ordinal(self.render_target.ldr_format, &LdrRenderTargetFormat::ALL)),
        );
        table.insert(
            "depth_format".to_string(),
            Value::Integer(enum_ordinal(
                self.render_target.depth_format,
                &DepthRenderTargetFormat::ALL,
            )),
        );
        table.insert(
            "sample_count".to_string(),
            Value::Integer(i64::from(self.render_target.sample_count.unwrap_or(1))),
        );
        table.insert(
            COLOR_VISION_DEFICIENCY_KEY.to_string(),
            Value::Integer(enum_ordinal(
                Some(self.color_vision.deficiency),
                &ColorVisionDeficiency::ALL,
            )),
        );
        table.insert(
            COLOR_VISION_MODE_KEY.to_string(),
            Value::Integer(enum_ordinal(Some(self.color_vision.mode), &ColorVisionMode::ALL)),
        );
        table.insert(
            COLOR_VISION_STRENGTH_KEY.to_string(),
            Value::Float(f64::from(self.color_vision.strength)),
        );
        if !self.quality_levels.is_empty() {
            for level in 0..self.quality_levels.len() {
                resolved_render_target(&self.render_target_at(Some(level)))?;
            }
            let levels = self
                .quality_levels
                .iter()
                .map(|level| Value::Table(level.to_table()))
                .collect();
            table.insert(QUALITY_LEVELS_KEY.to_string(), Value::Array(levels));
        }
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
                                asset_type: Some(crate::AcaciaRenderer3DId::ASSET_TYPE.to_string()),
                            },
                            tooltip: Some("Renderer asset used by Camera3D sources at project startup.".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "default_camera2d_renderer".to_string(),
                            label: "Default Camera2D Renderer".to_string(),
                            field_type: SettingsFieldType::AssetRef {
                                asset_type: Some(crate::AcaciaRenderer2DId::ASSET_TYPE.to_string()),
                            },
                            tooltip: Some(
                                "Renderer asset used by Camera2D sources when the 2D compositor is active.".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
                SettingsSection {
                    title: "Camera Exposure".to_string(),
                    fields: vec![SettingsFieldDef {
                        key: EXPOSURE_MODE_KEY.to_string(),
                        label: "Default Camera3D Exposure Mode".to_string(),
                        field_type: SettingsFieldType::Enum,
                        tooltip: Some("Exposure mode of each Camera3D that does not choose one.".to_string()),
                        range: None,
                        variants: Some(ExposureMode::ALL.iter().map(|mode| mode.name().to_string()).collect()),
                    }],
                },
                SettingsSection {
                    title: "Color Vision".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: COLOR_VISION_MODE_KEY.to_string(),
                            label: "Color Vision Filter".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "What the color vision filter does to the frame a game starts with, before its \
                                 options change it."
                                    .to_string(),
                            ),
                            range: None,
                            variants: Some(
                                ColorVisionMode::ALL
                                    .iter()
                                    .map(|mode| mode.name().to_string())
                                    .collect(),
                            ),
                        },
                        SettingsFieldDef {
                            key: COLOR_VISION_DEFICIENCY_KEY.to_string(),
                            label: "Color Vision Deficiency".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("The deficiency the filter simulates or corrects for.".to_string()),
                            range: None,
                            variants: Some(
                                ColorVisionDeficiency::ALL
                                    .iter()
                                    .map(|deficiency| deficiency.name().to_string())
                                    .collect(),
                            ),
                        },
                        SettingsFieldDef {
                            key: COLOR_VISION_STRENGTH_KEY.to_string(),
                            label: "Color Vision Strength".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "How strong the deficiency is, from 0 for normal color vision to 1 for none of \
                                 the cone."
                                    .to_string(),
                            ),
                            range: Some(SettingsRange { min: 0.0, max: 1.0 }),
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
                            variants: Some(
                                HdrRenderTargetFormat::ALL
                                    .iter()
                                    .map(|format| format.name().to_string())
                                    .collect(),
                            ),
                        },
                        SettingsFieldDef {
                            key: "ldr_format".to_string(),
                            label: "LDR Format".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: None,
                            range: None,
                            variants: Some(
                                LdrRenderTargetFormat::ALL
                                    .iter()
                                    .map(|format| format.name().to_string())
                                    .collect(),
                            ),
                        },
                        SettingsFieldDef {
                            key: "depth_format".to_string(),
                            label: "Depth Format".to_string(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: None,
                            range: None,
                            variants: Some(
                                DepthRenderTargetFormat::ALL
                                    .iter()
                                    .map(|format| format.name().to_string())
                                    .collect(),
                            ),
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
                SettingsSection {
                    title: "Quality Levels".to_string(),
                    fields: vec![SettingsFieldDef {
                        key: QUALITY_LEVELS_KEY.to_string(),
                        label: "Quality Levels".to_string(),
                        field_type: SettingsFieldType::List {
                            element: Box::new(SettingsFieldDef {
                                key: "element".to_string(),
                                label: "Quality Level".to_string(),
                                field_type: SettingsFieldType::Record {
                                    fields: AcaciaRenderQualityLevel::schema_fields(),
                                },
                                tooltip: None,
                                range: None,
                                variants: None,
                            }),
                        },
                        tooltip: Some(
                            "Levels a game draws at in place of these settings, lowest first; each changes only \
                             what it sets."
                                .to_string(),
                        ),
                        range: None,
                        variants: None,
                    }],
                },
            ],
        }
    }
}

#[cfg(test)]
#[path = "tests/settings/mod.rs"]
mod tests;
