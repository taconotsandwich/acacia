//! HDR bloom feature.
//!
//! The feature builds a bounded three-pass bloom chain:
//!
//! 1. `bloom_prefilter` extracts bright HDR energy into a half-resolution target.
//! 2. `bloom_blur` spreads the extracted highlights.
//! 3. `bloom_combine` adds the blurred bloom into a full-resolution
//!    `bloomed_hdr` target.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::{BufferUsages, GpuDevice, StreamedBuffer};
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::uniforms::{BloomBlurParamsGpu, BloomCombineParamsGpu, BloomPrefilterParamsGpu};
use crate::zone::{BloomOverride, in_view};
use gpu::{
    BloomPipelines, BloomShaderPackages, combine_bind_group, linear_sampler,
    texture_params_bind_group,
};

mod gpu;

const MAX_BLUR_RADIUS: u32 = 8;

/// Runtime settings for [`BloomFeature`]. The zones that reach a camera
/// blend their [`BloomOverride`] into them for its view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloomConfig {
    pub enabled: bool,
    pub threshold: f32,
    pub intensity: f32,
    pub scatter: f32,
    pub max_iterations: u32,
}

impl Default for BloomConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 1.0,
            intensity: 0.8,
            scatter: 0.7,
            max_iterations: 4,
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
pub struct BloomFeature {
    config: BloomConfig,
    /// Build-once cache for the three bloom pipelines (prefilter/blur/combine),
    /// shared by all three per-frame execute closures. Keyed on the `f16`/`f32`
    /// shader variant and the HDR target format.
    pipelines: Arc<PostPipelineCell<BloomPipelines>>,
    prefilter_params: StreamedBuffer,
    blur_params: StreamedBuffer,
    combine_params: StreamedBuffer,
}

impl BloomFeature {
    pub fn new() -> Self {
        Self::with_config(BloomConfig::default())
    }

    pub fn with_config(config: BloomConfig) -> Self {
        let params = |label| StreamedBuffer::new(label, BufferUsages::UNIFORM);
        Self {
            config,
            pipelines: PostPipelineCell::new(),
            prefilter_params: params("bloom_prefilter_params"),
            blur_params: params("bloom_blur_params"),
            combine_params: params("bloom_combine_params"),
        }
    }

    pub fn config(&self) -> BloomConfig {
        self.config
    }

    /// The settings of the view being built: this feature's, with the bloom
    /// of the view's zones blended in.
    pub(crate) fn view_config(&self, world: &World) -> BloomConfig {
        in_view(world, BloomOverride::inherit(&self.config)).applied_to(self.config)
    }
}

impl Default for BloomFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for BloomFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::bloom"
    }

    fn name(&self) -> &str {
        "Bloom"
    }

    fn description(&self) -> &str {
        "Extracts bright HDR highlights, blurs them, and produces a bloomed HDR target"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("bloomed_hdr".into()),
            PipelineSlot::Color("bloom_result".into()),
        ]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), String> {
        if !self.is_active() || !self.draws_in_output(world) || !self.view_config(world).enabled {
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
        bloom_pipelines(&self.pipelines, &gpu, hdr_format, &shader_packages)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !self.is_active() {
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
            b.write_color_scaled_matching("bloom_prefilter", hdr_format, &input, 0.5);
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get(input.as_str()) else {
                    tracing::warn!("bloom_prefilter: {input} resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("bloom_prefilter: {input} texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("bloom_prefilter: {input} texture view failed");
                    return;
                };

                let device = res.gpu;
                let Ok(pipelines) =
                    bloom_pipelines(&prefilter_cell, device, hdr_format, &prefilter_shaders)
                else {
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
                let Ok(params_buffer) =
                    prefilter_params.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    })
                else {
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

        let blur_cell = Arc::clone(&self.pipelines);
        let blur_shaders = Arc::clone(&shader_packages);
        let blur_params = self.blur_params.clone();
        graph.add_pass("bloom_blur", move |b| {
            b.read("bloom_prefilter");
            b.write_color_matching("bloom_result", hdr_format, "bloom_prefilter");
            b.set_execute(move |ctx, res| {
                let Some(&prefilter_id) = res.resource_names.get("bloom_prefilter") else {
                    tracing::warn!("bloom_blur: bloom_prefilter resource not found");
                    return;
                };
                let Some(prefilter_handle) = res.allocations.texture_handle(prefilter_id) else {
                    tracing::warn!("bloom_blur: bloom_prefilter texture handle missing");
                    return;
                };
                let Ok(prefilter_view) = res.textures.view(prefilter_handle) else {
                    tracing::warn!("bloom_blur: bloom_prefilter texture view failed");
                    return;
                };

                let device = res.gpu;
                let Ok(pipelines) = bloom_pipelines(&blur_cell, device, hdr_format, &blur_shaders)
                else {
                    return;
                };
                let Ok(sampler) = linear_sampler(device, "bloom_blur_sampler") else {
                    return;
                };
                let input = res.textures.texture(prefilter_handle).unwrap();
                let params = BloomBlurParamsGpu {
                    texel_size: [1.0 / input.width() as f32, 1.0 / input.height() as f32].into(),
                    radius: settings.blur_radius as f32,
                    _padding: 0.0,
                };
                let Ok(params_buffer) =
                    blur_params.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    })
                else {
                    return;
                };
                let Ok(bind_group) = texture_params_bind_group(
                    device,
                    "bloom_blur_bg",
                    &pipelines.texture_params_layout,
                    prefilter_view,
                    &sampler,
                    &params_buffer,
                ) else {
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&pipelines.blur_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });

        let combine_cell = Arc::clone(&self.pipelines);
        let combine_shaders = Arc::clone(&shader_packages);
        let combine_params = self.combine_params.clone();
        graph.add_pass("bloom_combine", move |b| {
            let input = b.read_scene_color();
            b.read("bloom_result");
            b.write_color_matching("bloomed_hdr", hdr_format, &input);
            b.publish_scene_color("bloomed_hdr");
            b.set_execute(move |ctx, res| {
                let Some(&hdr_id) = res.resource_names.get(input.as_str()) else {
                    tracing::warn!("bloom_combine: {input} resource not found");
                    return;
                };
                let Some(&bloom_id) = res.resource_names.get("bloom_result") else {
                    tracing::warn!("bloom_combine: bloom_result resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("bloom_combine: {input} texture handle missing");
                    return;
                };
                let Some(bloom_handle) = res.allocations.texture_handle(bloom_id) else {
                    tracing::warn!("bloom_combine: bloom_result texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("bloom_combine: {input} texture view failed");
                    return;
                };
                let Ok(bloom_view) = res.textures.view(bloom_handle) else {
                    tracing::warn!("bloom_combine: bloom_result texture view failed");
                    return;
                };

                let device = res.gpu;
                let Ok(pipelines) =
                    bloom_pipelines(&combine_cell, device, hdr_format, &combine_shaders)
                else {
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
                let Ok(params_buffer) =
                    combine_params.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    })
                else {
                    return;
                };
                let Ok(bind_group) = combine_bind_group(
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
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

fn bloom_pipelines(
    cell: &PostPipelineCell<BloomPipelines>,
    gpu: &GpuDevice,
    hdr_format: acacia_gpu::TextureFormat,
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
