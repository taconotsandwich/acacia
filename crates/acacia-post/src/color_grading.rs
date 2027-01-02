//! HDR color grading feature.
//!
//! The feature applies exposure, contrast, saturation, temperature, and tint to
//! a new HDR target consumed by downstream tonemapping, backed by the shared
//! [`acacia_render::filters`] color-matrix pass.

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{asset_field, enum_field, f32_field, setting_asset, setting_enum, setting_f32};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_render::filters::{
    ColorMatrixSpec, FilterGpu, FilterGpuCell, FilterKind, FilterUniformSlot, record_color_matrix,
};
use acacia_render::{RenderTargetSettings, ResourceSizing};
use acacia_shader::ShaderVariantCache;

use crate::setting_input::finite_setting;
use crate::zone::{ColorGradingOverride, in_view};

/// Color grading operating mode.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ColorGradingMode {
    Off,
    Simple,
}

/// Runtime settings for [`AcaciaColorGradingFeature`]. The zones that reach a
/// camera blend their [`ColorGradingOverride`] into them for its view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColorGradingConfig {
    pub(crate) mode: ColorGradingMode,
    pub(crate) post_exposure: f32,
    pub(crate) contrast: f32,
    pub(crate) saturation: f32,
    pub(crate) temperature: f32,
    pub(crate) tint: f32,
}

impl Default for ColorGradingConfig {
    fn default() -> Self {
        Self {
            mode: ColorGradingMode::Simple,
            post_exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct ColorGradingSettings {
    post_exposure: f32,
    contrast: f32,
    saturation: f32,
    temperature: f32,
    tint: f32,
}

impl ColorGradingSettings {
    fn from_config(config: ColorGradingConfig) -> Self {
        Self {
            post_exposure: config.post_exposure.clamp(-10.0, 10.0),
            contrast: config.contrast.clamp(0.0, 4.0),
            saturation: config.saturation.clamp(0.0, 4.0),
            temperature: config.temperature.clamp(-1.0, 1.0),
            tint: config.tint.clamp(-1.0, 1.0),
        }
    }
}

/// HDR color grading render feature that produces `color_graded_hdr`.
pub struct AcaciaColorGradingFeature {
    config: ColorGradingConfig,
    filter_gpu: FilterGpuCell,
    params: FilterUniformSlot,
}

impl AcaciaColorGradingFeature {
    /// The feature with the settings a new `AcaciaColorGradingFeatureAsset` saves.
    pub fn new() -> Self {
        Self::with_config(ColorGradingConfig::default())
    }

    pub(crate) fn with_config(config: ColorGradingConfig) -> Self {
        Self {
            config,
            filter_gpu: FilterGpuCell::new(),
            params: FilterUniformSlot::new("color_grading_params"),
        }
    }

    #[cfg(test)]
    pub(crate) fn config(&self) -> ColorGradingConfig {
        self.config
    }

    /// Whether the feature grades the image.
    pub fn mode(&self) -> ColorGradingMode {
        self.config.mode
    }

    /// Set whether the feature grades the image.
    pub fn set_mode(&mut self, mode: ColorGradingMode) {
        self.config.mode = mode;
    }

    /// Stops of exposure added before grading.
    pub fn post_exposure(&self) -> f32 {
        self.config.post_exposure
    }

    /// Set the stops of exposure added before grading; a value that is not
    /// finite changes nothing.
    pub fn set_post_exposure(&mut self, post_exposure: f32) {
        self.config.post_exposure = finite_setting(post_exposure, self.config.post_exposure, f32::MIN, f32::MAX);
    }

    /// How far colours spread from mid grey; `1` leaves them.
    pub fn contrast(&self) -> f32 {
        self.config.contrast
    }

    /// Set how far colours spread from mid grey; a value that is not finite
    /// changes nothing.
    pub fn set_contrast(&mut self, contrast: f32) {
        self.config.contrast = finite_setting(contrast, self.config.contrast, f32::MIN, f32::MAX);
    }

    /// How colourful the image is; `1` leaves it.
    pub fn saturation(&self) -> f32 {
        self.config.saturation
    }

    /// Set how colourful the image is; a value that is not finite changes
    /// nothing.
    pub fn set_saturation(&mut self, saturation: f32) {
        self.config.saturation = finite_setting(saturation, self.config.saturation, f32::MIN, f32::MAX);
    }

    /// How warm the white balance is; `0` leaves it.
    pub fn temperature(&self) -> f32 {
        self.config.temperature
    }

    /// Set how warm the white balance is; a value that is not finite changes
    /// nothing.
    pub fn set_temperature(&mut self, temperature: f32) {
        self.config.temperature = finite_setting(temperature, self.config.temperature, f32::MIN, f32::MAX);
    }

    /// The green to magenta shift of the white balance; `0` leaves it.
    pub fn tint(&self) -> f32 {
        self.config.tint
    }

    /// Set the green to magenta shift of the white balance; a value that is
    /// not finite changes nothing.
    pub fn set_tint(&mut self, tint: f32) {
        self.config.tint = finite_setting(tint, self.config.tint, f32::MIN, f32::MAX);
    }

    /// The settings of the view being built: this feature's, layered with any
    /// per-camera overrides and then the view's spatial zones (`renderer <
    /// CameraRenderOverrides < Zone`).
    pub(crate) fn view_config(&self, world: &World) -> ColorGradingConfig {
        let mut base = self.config;
        let mut active_mode = if base.mode == ColorGradingMode::Off {
            ColorGradingMode::Simple
        } else {
            base.mode
        };
        if let Some(overrides) = acacia_render::engine::current_camera_render_overrides(world) {
            if let Some(SettingValue::Enum(mode)) = overrides.feature_setting(self.id(), "mode") {
                base.mode = if *mode == 0 {
                    ColorGradingMode::Off
                } else {
                    active_mode = ColorGradingMode::Simple;
                    ColorGradingMode::Simple
                };
            }
            if let Some(SettingValue::Float(v)) = overrides.feature_setting(self.id(), "post_exposure")
                && v.is_finite()
            {
                base.post_exposure = *v;
            }
            if let Some(SettingValue::Float(v)) = overrides.feature_setting(self.id(), "contrast")
                && v.is_finite()
            {
                base.contrast = *v;
            }
            if let Some(SettingValue::Float(v)) = overrides.feature_setting(self.id(), "saturation")
                && v.is_finite()
            {
                base.saturation = *v;
            }
            if let Some(SettingValue::Float(v)) = overrides.feature_setting(self.id(), "temperature")
                && v.is_finite()
            {
                base.temperature = *v;
            }
            if let Some(SettingValue::Float(v)) = overrides.feature_setting(self.id(), "tint")
                && v.is_finite()
            {
                base.tint = *v;
            }
            if let Some(enabled) = overrides.feature_enabled(self.id()) {
                base.mode = if enabled { active_mode } else { ColorGradingMode::Off };
            }
        }
        in_view(world, ColorGradingOverride::from_base(&base)).applied_to(ColorGradingConfig {
            mode: active_mode,
            ..base
        })
    }

    fn camera_override_enables(&self, world: &World) -> bool {
        acacia_render::engine::current_camera_render_overrides(world)
            .and_then(|overrides| overrides.feature_enabled(self.id()))
            == Some(true)
    }
}

impl Default for AcaciaColorGradingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaColorGradingFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::color_grading"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        300
    }

    fn name(&self) -> &str {
        "Color Grading"
    }

    fn description(&self) -> &str {
        "Applies HDR exposure and color grading controls before tonemapping"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !self.is_active() && !self.camera_override_enables(world) {
                return;
            }
            let config = self.view_config(world);
            if config.mode == ColorGradingMode::Off {
                return;
            }

            let hdr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;
            let settings = ColorGradingSettings::from_config(config);

            let cell = self.filter_gpu.clone();
            let params_slot = self.params.clone();
            graph.add_pass("color_grading", move |b| {
                let input = b.read_scene_color();
                b.write_color_sized(
                    "color_graded_hdr",
                    hdr_format,
                    ResourceSizing::Matching {
                        resource: input,
                        scale: 1.0,
                    },
                );
                b.publish_scene_color("color_graded_hdr");
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(hdr_handle) = res.allocations.texture_handle(input) else {
                        tracing::warn!("color_grading: input texture handle missing");
                        return;
                    };
                    let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                        tracing::warn!("color_grading: input texture view failed");
                        return;
                    };
                    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
                        tracing::warn!("color_grading: ShaderVariantCache missing");
                        return;
                    };
                    let Ok(filters) = FilterGpu::resolve(Some(world), &cell, res.gpu, &shaders) else {
                        tracing::warn!("color_grading: shared filter shaders unavailable");
                        return;
                    };
                    let spec = ColorMatrixSpec::color_grading(
                        settings.post_exposure,
                        settings.temperature,
                        settings.tint,
                        settings.contrast,
                        settings.saturation,
                    );
                    if let Err(error) = record_color_matrix(
                        ctx,
                        res.gpu,
                        &filters,
                        &params_slot,
                        hdr_format,
                        1,
                        hdr_view,
                        None,
                        &spec,
                    ) {
                        tracing::warn!("color_grading failed: {error}");
                    }
                });
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.mode != ColorGradingMode::Off
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaColorGradingFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("color_graded_hdr".into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if (!self.is_active() && !self.camera_override_enables(world))
            || !self.draws_in_output(world)
            || self.view_config(world).mode == ColorGradingMode::Off
        {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return Err(acacia_render::PipelineWarmupError::MissingResource(
                "baked shared filter shader packages are missing",
            ));
        };
        let filters = FilterGpu::resolve(Some(world), &self.filter_gpu, &gpu, &shaders)?;
        filters.pipeline(&gpu, FilterKind::ColorMatrix, hdr_format, 1)?;
        Ok(())
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                enum_field("mode", 1, &["Off", "Simple"]),
                f32_field("post_exposure", 0.0, None, None),
                f32_field("contrast", 1.0, None, None),
                f32_field("saturation", 1.0, None, None),
                f32_field("temperature", 0.0, None, None),
                f32_field("tint", 0.0, None, None),
                asset_field("lut", "acacia.image.texture"),
            ],
        )
        .expect("color grading settings schema")
    }

    /// A lookup table is refused: the grading draws without one.
    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        if setting_asset(settings, "lut")?.is_some() {
            return Err(FeatureSettingError::UnsupportedValue {
                key: "lut".to_owned(),
                reason: "color grading draws without a lookup table".to_owned(),
            });
        }
        self.config = ColorGradingConfig {
            mode: match setting_enum(settings, "mode")? {
                0 => ColorGradingMode::Off,
                _ => ColorGradingMode::Simple,
            },
            post_exposure: setting_f32(settings, "post_exposure")?,
            contrast: setting_f32(settings, "contrast")?,
            saturation: setting_f32(settings, "saturation")?,
            temperature: setting_f32(settings, "temperature")?,
            tint: setting_f32(settings, "tint")?,
        };
        Ok(())
    }

    fn handles_camera_override_disable(&self) -> bool {
        true
    }

    fn handles_camera_override_settings(&self) -> bool {
        true
    }
}

#[cfg(test)]
#[path = "tests/color_grading/mod.rs"]
mod tests;
