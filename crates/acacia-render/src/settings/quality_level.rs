//! One quality level of the project render pipeline, and its settings form.

use acacia_app::SettingsError;
#[cfg(any(feature = "authoring", test))]
use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsRange};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_rhi::{GRAPHICS_FEATURE_NAMES, GraphicsFeatures};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

#[cfg(any(feature = "authoring", test))]
use super::enum_ordinal;
use super::{enum_from_table, invalid_value, render_scale, sample_count};
use crate::camera_source::CameraSourceKind;
use crate::config::{HdrRenderTargetFormat, RenderTargetConfig};

const DEFAULT_CAMERA3D_RENDERER_KEY: &str = "default_camera3d_renderer";
const DEFAULT_CAMERA2D_RENDERER_KEY: &str = "default_camera2d_renderer";
const RENDERER_SUBSTITUTIONS_KEY: &str = "renderer_substitutions";
const RENDER_SCALE_KEY: &str = "render_scale";
const SAMPLE_COUNT_KEY: &str = "sample_count";
const HDR_FORMAT_KEY: &str = "hdr_format";
const MINIMUM_FEATURES_KEY: &str = "minimum_features";

/// What one quality level changes of the
/// [`AcaciaRenderPipelineAsset`](super::AcaciaRenderPipelineAsset) it belongs
/// to; everything it leaves unset comes from the asset. Each default
/// renderer it names replaces the asset's default of that camera kind, a
/// camera that names a renderer it substitutes draws with the substitute, and
/// each render target value it sets replaces the asset's. Automatic selection
/// takes the last level whose minimum features the graphics device has.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct AcaciaRenderQualityLevel {
    #[serde(default)]
    default_camera3d_renderer: Option<String>,
    #[serde(default)]
    default_camera2d_renderer: Option<String>,
    #[serde(default)]
    renderer_substitutions: Vec<(String, String)>,
    #[serde(default)]
    render_target: RenderTargetConfig,
    #[serde(default = "GraphicsFeatures::empty")]
    minimum_features: GraphicsFeatures,
}

impl Default for AcaciaRenderQualityLevel {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderQualityLevel {
    /// A level that changes nothing and any device meets.
    pub fn new() -> Self {
        Self {
            default_camera3d_renderer: None,
            default_camera2d_renderer: None,
            renderer_substitutions: Vec::new(),
            render_target: RenderTargetConfig::default(),
            minimum_features: GraphicsFeatures::empty(),
        }
    }

    /// Draw the cameras of `source` that name no renderer with `renderer`, an
    /// asset reference.
    #[must_use]
    pub fn with_default_renderer_for_source(mut self, source: CameraSourceKind, renderer: impl Into<String>) -> Self {
        let renderer = Some(renderer.into());
        match source {
            CameraSourceKind::Camera3D => self.default_camera3d_renderer = renderer,
            CameraSourceKind::Camera2D => self.default_camera2d_renderer = renderer,
        }
        self
    }

    /// Draw each camera that names `renderer` with `substitute`, both asset
    /// references, in place of any substitute set for `renderer` before.
    #[must_use]
    pub fn with_renderer_substitution(mut self, renderer: impl Into<String>, substitute: impl Into<String>) -> Self {
        let renderer = renderer.into();
        self.renderer_substitutions.retain(|(named, _)| *named != renderer);
        self.renderer_substitutions.push((renderer, substitute.into()));
        self
    }

    #[must_use]
    pub fn with_render_scale(mut self, render_scale: f32) -> Self {
        self.render_target.render_scale = Some(render_scale);
        self
    }

    /// The MSAA sample count: 1, 2, 4 or 8.
    #[must_use]
    pub fn with_sample_count(mut self, sample_count: u32) -> Self {
        self.render_target.sample_count = Some(sample_count);
        self
    }

    #[must_use]
    pub fn with_hdr_format(mut self, hdr_format: HdrRenderTargetFormat) -> Self {
        self.render_target.hdr_format = Some(hdr_format);
        self
    }

    /// The graphics features a device must have for automatic selection to
    /// take this level.
    #[must_use]
    pub fn with_minimum_features(mut self, minimum_features: GraphicsFeatures) -> Self {
        self.minimum_features = minimum_features;
        self
    }

    /// The renderer reference this level draws the cameras of `source` that
    /// name none with, when it sets one.
    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn default_renderer_for_source(&self, source: CameraSourceKind) -> Option<&str> {
        match source {
            CameraSourceKind::Camera3D => self.default_camera3d_renderer.as_deref(),
            CameraSourceKind::Camera2D => self.default_camera2d_renderer.as_deref(),
        }
    }

    /// `(renderer, substitute)` reference pairs.
    #[cfg(any(feature = "authoring", test))]
    pub(crate) fn renderer_substitutions(&self) -> &[(String, String)] {
        &self.renderer_substitutions
    }

    pub(crate) fn minimum_features(&self) -> GraphicsFeatures {
        self.minimum_features
    }

    /// `base` with each value this level sets in place.
    pub(crate) fn render_target_over(&self, base: &RenderTargetConfig) -> RenderTargetConfig {
        RenderTargetConfig {
            render_scale: self.render_target.render_scale.or(base.render_scale),
            hdr_format: self.render_target.hdr_format.or(base.hdr_format),
            ldr_format: base.ldr_format,
            depth_format: base.depth_format,
            sample_count: self.render_target.sample_count.or(base.sample_count),
        }
    }

    /// Read a level from its settings `table`, saved at `field`.
    pub(super) fn from_table(table: &Table, field: &str) -> Result<Self, SettingsError> {
        Self::read(table).map_err(|error| match error {
            SettingsError::InvalidValue { field: key, message } => SettingsError::InvalidValue {
                field: format!("{field}.{key}"),
                message,
            },
            error => error,
        })
    }

    fn read(table: &Table) -> Result<Self, SettingsError> {
        let set = |key: &str| table.get(key).is_some();
        Ok(Self {
            default_camera3d_renderer: renderer_reference(table, DEFAULT_CAMERA3D_RENDERER_KEY)?,
            default_camera2d_renderer: renderer_reference(table, DEFAULT_CAMERA2D_RENDERER_KEY)?,
            renderer_substitutions: renderer_substitutions(table)?,
            render_target: RenderTargetConfig {
                render_scale: set(RENDER_SCALE_KEY).then(|| render_scale(table)).transpose()?,
                hdr_format: set(HDR_FORMAT_KEY)
                    .then(|| enum_from_table(table, HDR_FORMAT_KEY, &HdrRenderTargetFormat::ALL))
                    .transpose()?,
                ldr_format: None,
                depth_format: None,
                sample_count: set(SAMPLE_COUNT_KEY).then(|| sample_count(table)).transpose()?,
            },
            minimum_features: minimum_features(table)?,
        })
    }

    /// The settings table of this level, holding only what it sets.
    #[cfg(any(feature = "authoring", test))]
    pub(super) fn to_table(&self) -> Table {
        let mut table = Table::new();
        for (key, renderer) in [
            (DEFAULT_CAMERA3D_RENDERER_KEY, &self.default_camera3d_renderer),
            (DEFAULT_CAMERA2D_RENDERER_KEY, &self.default_camera2d_renderer),
        ] {
            if let Some(renderer) = renderer {
                table.insert(key.to_string(), Value::String(renderer.clone()));
            }
        }
        if !self.renderer_substitutions.is_empty() {
            let substitutions = self
                .renderer_substitutions
                .iter()
                .map(|(renderer, substitute)| (renderer.clone(), Value::String(substitute.clone())))
                .collect();
            table.insert(RENDERER_SUBSTITUTIONS_KEY.to_string(), Value::Table(substitutions));
        }
        if let Some(render_scale) = self.render_target.render_scale {
            table.insert(RENDER_SCALE_KEY.to_string(), Value::Float(f64::from(render_scale)));
        }
        if let Some(sample_count) = self.render_target.sample_count {
            table.insert(SAMPLE_COUNT_KEY.to_string(), Value::Integer(i64::from(sample_count)));
        }
        if let Some(hdr_format) = self.render_target.hdr_format {
            table.insert(
                HDR_FORMAT_KEY.to_string(),
                Value::Integer(enum_ordinal(Some(hdr_format), &HdrRenderTargetFormat::ALL)),
            );
        }
        if !self.minimum_features.is_empty() {
            let names = GRAPHICS_FEATURE_NAMES
                .into_iter()
                .filter(|(feature, _)| self.minimum_features.contains(*feature))
                .map(|(_, name)| Value::String(name.to_string()))
                .collect();
            table.insert(MINIMUM_FEATURES_KEY.to_string(), Value::Array(names));
        }
        table
    }

    /// The fields of one level in the project settings schema.
    #[cfg(any(feature = "authoring", test))]
    pub(super) fn schema_fields() -> Vec<SettingsFieldDef> {
        let field = |key: &str, label: &str, field_type, tooltip: &str| SettingsFieldDef {
            key: key.to_string(),
            label: label.to_string(),
            field_type,
            tooltip: Some(tooltip.to_string()),
            range: None,
            variants: None,
        };
        vec![
            field(
                DEFAULT_CAMERA3D_RENDERER_KEY,
                "Default Camera3D Renderer",
                SettingsFieldType::AssetRef {
                    asset_type: Some(crate::AcaciaRenderer3DId::ASSET_TYPE.to_string()),
                },
                "Renderer of Camera3D sources at this level, in place of the project's.",
            ),
            field(
                DEFAULT_CAMERA2D_RENDERER_KEY,
                "Default Camera2D Renderer",
                SettingsFieldType::AssetRef {
                    asset_type: Some(crate::AcaciaRenderer2DId::ASSET_TYPE.to_string()),
                },
                "Renderer of Camera2D sources at this level, in place of the project's.",
            ),
            SettingsFieldDef {
                range: Some(SettingsRange { min: 0.1, max: 4.0 }),
                ..field(
                    RENDER_SCALE_KEY,
                    "Render Scale",
                    SettingsFieldType::Float,
                    "Render scale at this level, in place of the project's.",
                )
            },
            field(
                SAMPLE_COUNT_KEY,
                "MSAA Samples",
                SettingsFieldType::Int,
                "MSAA sample count at this level, in place of the project's.",
            ),
            SettingsFieldDef {
                variants: Some(
                    HdrRenderTargetFormat::ALL
                        .iter()
                        .map(|format| format.name().to_string())
                        .collect(),
                ),
                ..field(
                    HDR_FORMAT_KEY,
                    "HDR Format",
                    SettingsFieldType::Enum,
                    "HDR format at this level, in place of the project's.",
                )
            },
            field(
                MINIMUM_FEATURES_KEY,
                "Minimum Features",
                SettingsFieldType::List {
                    element: Box::new(field(
                        "element",
                        "Feature",
                        SettingsFieldType::String,
                        "A graphics feature by name, such as MULTI_DRAW_INDIRECT.",
                    )),
                },
                "Graphics features a device needs for automatic selection to take this level.",
            ),
        ]
    }
}

/// The renderer reference saved at `key`; an empty one sets none.
fn renderer_reference(table: &Table, key: &'static str) -> Result<Option<String>, SettingsError> {
    let Some(value) = table.get(key) else {
        return Ok(None);
    };
    let reference = value.as_str().ok_or_else(|| invalid_value(key, "expected a string"))?;
    Ok(Some(reference.to_string()).filter(|reference| !reference.trim().is_empty()))
}

/// The substitutions saved as a table from each renderer reference to its
/// substitute's.
fn renderer_substitutions(table: &Table) -> Result<Vec<(String, String)>, SettingsError> {
    let Some(value) = table.get(RENDERER_SUBSTITUTIONS_KEY) else {
        return Ok(Vec::new());
    };
    let substitutions = value.as_table().ok_or_else(|| {
        invalid_value(
            RENDERER_SUBSTITUTIONS_KEY,
            "expected a table from renderer to substitute",
        )
    })?;
    substitutions
        .iter()
        .map(|(renderer, substitute)| {
            let substitute = substitute.as_str().ok_or_else(|| {
                invalid_value(
                    &format!("{RENDERER_SUBSTITUTIONS_KEY}.{renderer}"),
                    "expected a renderer reference",
                )
            })?;
            Ok((renderer.clone(), substitute.to_string()))
        })
        .collect()
}

/// The graphics features saved by name.
fn minimum_features(table: &Table) -> Result<GraphicsFeatures, SettingsError> {
    let Some(value) = table.get(MINIMUM_FEATURES_KEY) else {
        return Ok(GraphicsFeatures::empty());
    };
    let names = value
        .as_array()
        .ok_or_else(|| invalid_value(MINIMUM_FEATURES_KEY, "expected an array of graphics feature names"))?;
    names.iter().try_fold(GraphicsFeatures::empty(), |features, name| {
        let name = name
            .as_str()
            .ok_or_else(|| invalid_value(MINIMUM_FEATURES_KEY, "expected an array of graphics feature names"))?;
        GRAPHICS_FEATURE_NAMES
            .into_iter()
            .find(|(_, known)| *known == name)
            .map(|(feature, _)| features | feature)
            .ok_or_else(|| invalid_value(MINIMUM_FEATURES_KEY, format!("unknown graphics feature \"{name}\"")))
    })
}

#[cfg(test)]
#[path = "../tests/settings/quality_level/mod.rs"]
mod tests;
