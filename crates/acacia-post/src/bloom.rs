//! HDR bloom feature.
//!
//! The feature builds a bounded four-pass bloom chain:
//!
//! 1. `bloom_prefilter` extracts bright HDR energy into a half-resolution target.
//! 2. `bloom_blur_x` and `bloom_blur` spread highlights via shared separable
//!    Gaussian blur.
//! 3. `bloom_combine` adds the blurred bloom into a full-resolution
//!    `bloomed_hdr` target.

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{f32_field, setting_f32, setting_u32, u32_field};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, StreamedBuffer};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_render::filters::{
    BlurAxis, FilterGpu, FilterGpuCell, FilterKind, FilterUniformSlot, SeparableBlurSpec, record_separable_blur,
};
use acacia_render::{RenderTargetSettings, ResourceSizing, engine::RhiRenderGraph};
use acacia_rhi::{BufferUsages, TextureFormat};
use acacia_shader::ShaderVariantCache;

use crate::fullscreen::{linear_sampler, two_texture_params_bind_group};
use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::setting_input::finite_setting;
use crate::uniforms::{BloomCombineParamsGpu, BloomPrefilterParamsGpu};
use crate::zone::{BloomOverride, in_view};
use gpu::{BloomPipelines, BloomShaderPackages, texture_params_bind_group};

mod gpu;

const MAX_BLUR_RADIUS: u32 = 8;

/// Runtime settings for [`AcaciaBloomFeature`]. The zones that reach a camera
/// blend their [`BloomOverride`] into them for its view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BloomConfig {
    pub(crate) enabled: bool,
    pub(crate) threshold: f32,
    pub(crate) intensity: f32,
    pub(crate) scatter: f32,
    pub(crate) max_iterations: u32,
}

impl Default for BloomConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 1.0,
            intensity: 0.8,
            scatter: 0.7,
            max_iterations: 6,
        }
    }
}

#[derive(Clone, Copy)]
struct BloomSettings {
    threshold: f32,
    intensity: f32,
    scatter: f32,
    blur_radius: u32,
}

impl BloomSettings {
    fn from_config(config: BloomConfig) -> Self {
        Self {
            threshold: config.threshold.max(0.0),
            intensity: config.intensity.max(0.0),
            scatter: config.scatter.clamp(0.0, 1.0),
            blur_radius: config.max_iterations.clamp(1, MAX_BLUR_RADIUS),
        }
    }
}

/// HDR bloom render feature that produces `bloomed_hdr`.
pub struct AcaciaBloomFeature {
    config: BloomConfig,
    /// Build-once cache for the bloom prefilter and combine pipelines, shared
    /// by per-frame execute closures. Keyed on the `f16`/`f32` shader variant
    /// and the HDR target format.
    pipelines: Arc<PostPipelineCell<BloomPipelines>>,
    filter_gpu: FilterGpuCell,
    prefilter_params: StreamedBuffer,
    blur_x_slot: FilterUniformSlot,
    blur_y_slot: FilterUniformSlot,
    combine_params: StreamedBuffer,
}

impl AcaciaBloomFeature {
    /// The feature with the settings a new `AcaciaBloomFeatureAsset` saves.
    pub fn new() -> Self {
        Self::with_config(BloomConfig::default())
    }

    pub(crate) fn with_config(config: BloomConfig) -> Self {
        let params = |label| StreamedBuffer::new(label, BufferUsages::UNIFORM);
        Self {
            config,
            pipelines: PostPipelineCell::new(),
            filter_gpu: FilterGpuCell::new(),
            prefilter_params: params("bloom_prefilter_params"),
            blur_x_slot: FilterUniformSlot::new("bloom_blur_x_params"),
            blur_y_slot: FilterUniformSlot::new("bloom_blur_y_params"),
            combine_params: params("bloom_combine_params"),
        }
    }

    #[cfg(test)]
    pub(crate) fn config(&self) -> BloomConfig {
        self.config
    }

    /// The brightness above which light blooms.
    pub fn threshold(&self) -> f32 {
        self.config.threshold
    }

    /// Set the brightness above which light blooms. A negative value sets
    /// `0`; a value that is not finite changes nothing.
    pub fn set_threshold(&mut self, threshold: f32) {
        self.config.threshold = finite_setting(threshold, self.config.threshold, 0.0, f32::MAX);
    }

    /// How much of the bloom is added to the image.
    pub fn intensity(&self) -> f32 {
        self.config.intensity
    }

    /// Set how much of the bloom is added to the image. A negative value
    /// sets `0`; a value that is not finite changes nothing.
    pub fn set_intensity(&mut self, intensity: f32) {
        self.config.intensity = finite_setting(intensity, self.config.intensity, 0.0, f32::MAX);
    }

    /// A second scale on the bloom added, from `0` to `1`.
    pub fn scatter(&self) -> f32 {
        self.config.scatter
    }

    /// Set the second scale on the bloom added, clamped to `0..=1`; a value
    /// that is not finite changes nothing.
    pub fn set_scatter(&mut self, scatter: f32) {
        self.config.scatter = finite_setting(scatter, self.config.scatter, 0.0, 1.0);
    }

    /// How many blur iterations spread the bloom, at least `1`.
    pub fn max_iterations(&self) -> u32 {
        self.config.max_iterations
    }

    /// Set how many blur iterations spread the bloom; `0` sets `1`.
    pub fn set_max_iterations(&mut self, max_iterations: u32) {
        self.config.max_iterations = max_iterations.max(1);
    }

    /// The settings of the view being built: this feature's, layered with any
    /// per-camera overrides and then the view's spatial zones (`renderer <
    /// CameraRenderOverrides < Zone`).
    pub(crate) fn view_config(&self, world: &World) -> BloomConfig {
        let mut base = self.config;
        if let Some(overrides) = acacia_render::engine::current_camera_render_overrides(world) {
            if let Some(enabled) = overrides.feature_enabled(self.id()) {
                base.enabled = enabled;
            }
            if let Some(SettingValue::Float(threshold)) = overrides.feature_setting(self.id(), "threshold")
                && threshold.is_finite()
                && *threshold >= 0.0
            {
                base.threshold = *threshold;
            }
            if let Some(SettingValue::Float(intensity)) = overrides.feature_setting(self.id(), "intensity")
                && intensity.is_finite()
                && *intensity >= 0.0
            {
                base.intensity = *intensity;
            }
            if let Some(SettingValue::Float(scatter)) = overrides.feature_setting(self.id(), "scatter")
                && scatter.is_finite()
                && (0.0..=1.0).contains(scatter)
            {
                base.scatter = *scatter;
            }
            if let Some(SettingValue::UInt(max_iterations)) = overrides.feature_setting(self.id(), "max_iterations")
                && *max_iterations >= 1
            {
                base.max_iterations = *max_iterations;
            }
        }
        in_view(world, BloomOverride::from_base(&base)).applied_to(base)
    }

    fn camera_override_enables(&self, world: &World) -> bool {
        acacia_render::engine::current_camera_render_overrides(world)
            .and_then(|overrides| overrides.feature_enabled(self.id()))
            == Some(true)
    }
}

impl Default for AcaciaBloomFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaBloomFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::bloom"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "Bloom"
    }

    fn description(&self) -> &str {
        "Extracts bright HDR highlights, blurs them, and produces a bloomed HDR target"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !self.is_active() && !self.camera_override_enables(world) {
                return;
            }
            let config = self.view_config(world);
            if !config.enabled {
                return;
            }

            let hdr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;
            let settings = BloomSettings::from_config(config);
            let shader_packages = Arc::new(BloomShaderPackages::from_world(world));

            let prefilter_cell = Arc::clone(&self.pipelines);
            let prefilter_shaders = Arc::clone(&shader_packages);
            let prefilter_params = self.prefilter_params.clone();
            graph.add_pass("bloom_prefilter", move |b| {
                let input = b.read_scene_color();
                b.write_color_sized(
                    "bloom_prefilter",
                    hdr_format,
                    ResourceSizing::Matching {
                        resource: input,
                        scale: 0.5,
                    },
                );
                b.set_execute(move |ctx, res| {
                    let Some(hdr_handle) = res.allocations.texture_handle(input) else {
                        tracing::warn!("bloom_prefilter: scene colour texture handle missing");
                        return;
                    };
                    let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                        tracing::warn!("bloom_prefilter: scene colour texture view failed");
                        return;
                    };

                    let device = res.gpu;
                    let Ok(pipelines) = bloom_pipelines(&prefilter_cell, device, hdr_format, &prefilter_shaders) else {
                        return;
                    };
                    let Ok(sampler) = linear_sampler(device, "bloom_prefilter_sampler") else {
                        return;
                    };
                    let params = BloomPrefilterParamsGpu {
                        threshold: settings.threshold,
                        knee: settings.threshold * 0.5,
                        _padding: glam::Vec2::ZERO,
                    };
                    let Ok(params_buffer) = prefilter_params.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    }) else {
                        return;
                    };
                    let Ok(bind_group) = texture_params_bind_group(
                        device,
                        "bloom_prefilter_bg",
                        &pipelines.texture_params_layout,
                        hdr_view,
                        &sampler,
                        &params_buffer,
                    ) else {
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(&pipelines.prefilter_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });

            for (pass_name, source_name, target_name, axis, uniform) in [
                (
                    "bloom_blur_x",
                    "bloom_prefilter",
                    "bloom_blur_x",
                    BlurAxis::Horizontal,
                    self.blur_x_slot.clone(),
                ),
                (
                    "bloom_blur",
                    "bloom_blur_x",
                    "bloom_result",
                    BlurAxis::Vertical,
                    self.blur_y_slot.clone(),
                ),
            ] {
                add_bloom_blur_pass(
                    graph,
                    (pass_name, source_name, target_name, axis),
                    hdr_format,
                    settings,
                    self.filter_gpu.clone(),
                    uniform,
                );
            }

            let combine_cell = Arc::clone(&self.pipelines);
            let combine_shaders = Arc::clone(&shader_packages);
            let combine_params = self.combine_params.clone();
            graph.add_pass("bloom_combine", move |b| {
                let input = b.read_scene_color();
                let bloom_id = b.read("bloom_result");
                b.write_color_sized(
                    "bloomed_hdr",
                    hdr_format,
                    ResourceSizing::Matching {
                        resource: input,
                        scale: 1.0,
                    },
                );
                b.publish_scene_color("bloomed_hdr");
                b.set_execute(move |ctx, res| {
                    let Some(hdr_handle) = res.allocations.texture_handle(input) else {
                        tracing::warn!("bloom_combine: scene colour texture handle missing");
                        return;
                    };
                    let Some(bloom_handle) = res.allocations.texture_handle(bloom_id) else {
                        tracing::warn!("bloom_combine: bloom_result texture handle missing");
                        return;
                    };
                    let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                        tracing::warn!("bloom_combine: scene colour texture view failed");
                        return;
                    };
                    let Ok(bloom_view) = res.textures.view(bloom_handle) else {
                        tracing::warn!("bloom_combine: bloom_result texture view failed");
                        return;
                    };

                    let device = res.gpu;
                    let Ok(pipelines) = bloom_pipelines(&combine_cell, device, hdr_format, &combine_shaders) else {
                        return;
                    };
                    let Ok(sampler) = linear_sampler(device, "bloom_combine_sampler") else {
                        return;
                    };
                    let params = BloomCombineParamsGpu {
                        intensity: settings.intensity,
                        scatter: settings.scatter,
                        _padding: glam::Vec2::ZERO,
                    };
                    let Ok(params_buffer) = combine_params.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    }) else {
                        return;
                    };
                    let Ok(bind_group) = two_texture_params_bind_group(
                        device,
                        "bloom_combine_bg",
                        &pipelines.combine_layout,
                        hdr_view,
                        bloom_view,
                        &sampler,
                        &params_buffer,
                    ) else {
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(&pipelines.combine_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaBloomFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("bloomed_hdr".into()),
            PipelineSlot::Color("bloom_result".into()),
        ]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if (!self.is_active() && !self.camera_override_enables(world))
            || !self.draws_in_output(world)
            || !self.view_config(world).enabled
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
        let shader_packages = BloomShaderPackages::from_world(world);
        bloom_pipelines(&self.pipelines, &gpu, hdr_format, &shader_packages)?;
        if let Some(shaders) = world.get_resource::<ShaderVariantCache>() {
            let filters = FilterGpu::resolve(Some(world), &self.filter_gpu, &gpu, &shaders)?;
            filters.pipeline(&gpu, FilterKind::SeparableBlur, hdr_format, 1)?;
        }
        Ok(())
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                f32_field("threshold", 1.0, Some(0.0), None),
                f32_field("intensity", 0.8, Some(0.0), None),
                f32_field("scatter", 0.7, Some(0.0), Some(1.0)),
                u32_field("max_iterations", 6, 1, None),
            ],
        )
        .expect("bloom settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = BloomConfig {
            enabled: true,
            threshold: setting_f32(settings, "threshold")?,
            intensity: setting_f32(settings, "intensity")?,
            scatter: setting_f32(settings, "scatter")?,
            max_iterations: setting_u32(settings, "max_iterations")?,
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

fn add_bloom_blur_pass(
    graph: &mut RhiRenderGraph,
    (pass_name, source_name, target_name, axis): (&'static str, &'static str, &'static str, BlurAxis),
    hdr_format: TextureFormat,
    settings: BloomSettings,
    filter_cell: FilterGpuCell,
    uniform: FilterUniformSlot,
) {
    graph.add_pass(pass_name, move |b| {
        let source_id = b.read(source_name);
        b.write_color_matching(target_name, hdr_format, source_name);
        b.set_execute_with_world(move |ctx, world, res| {
            let Some(source_handle) = res.allocations.texture_handle(source_id) else {
                tracing::warn!("{pass_name}: {source_name} texture handle missing");
                return;
            };
            let Ok(source_tex) = res.textures.texture(source_handle) else {
                tracing::warn!("{pass_name}: {source_name} texture metadata missing");
                return;
            };
            let size = (source_tex.width(), source_tex.height());
            let Ok(source_view) = res.textures.view(source_handle) else {
                tracing::warn!("{pass_name}: {source_name} texture view failed");
                return;
            };
            let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
                tracing::warn!("{pass_name}: ShaderVariantCache missing");
                return;
            };
            let Ok(filters) = FilterGpu::resolve(Some(world), &filter_cell, res.gpu, &shaders) else {
                tracing::warn!("{pass_name}: shared filter shaders unavailable");
                return;
            };
            let spec = SeparableBlurSpec::bloom(axis, size, settings.blur_radius, settings.scatter);
            if let Err(error) = record_separable_blur(
                ctx,
                res.gpu,
                &filters,
                &uniform,
                hdr_format,
                1,
                source_view,
                None,
                &spec,
            ) {
                tracing::warn!("{pass_name} failed: {error}");
            }
        });
    });
}

fn bloom_pipelines(
    cell: &PostPipelineCell<BloomPipelines>,
    gpu: &GpuDevice,
    hdr_format: acacia_rhi::TextureFormat,
    shader_packages: &BloomShaderPackages,
) -> Result<Arc<BloomPipelines>, acacia_gpu::GpuError> {
    let supports_f16 = gpu.supports_f16();
    let Some(shader_package) = shader_packages.select(supports_f16) else {
        return Err(acacia_gpu::GpuError::ShaderCompilation(
            "baked bloom shader package is missing".to_string(),
        ));
    };
    cell.get_or_try_build(
        PostPipelineKey {
            device: gpu.id(),
            supports_f16,
            target_format: hdr_format,
            // Bloom writes only its own targets, which no pass tests the
            // depth into.
            sample_count: 1,
        },
        || BloomPipelines::build(gpu, shader_package, hdr_format),
    )
}

#[cfg(test)]
#[path = "tests/bloom/mod.rs"]
mod tests;
