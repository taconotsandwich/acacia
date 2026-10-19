//! Fullscreen tone mapping feature.

use acacia_ecs::World;
use acacia_gpu::{BufferUsages, StreamedBuffer};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::fullscreen::FullscreenPipelineRes;
use crate::uniforms::TonemapParamsGpu;

/// Settings for fullscreen tone mapping. Exposure is not one of them: the
/// camera that renders the image owns it.
#[derive(Debug, Clone)]
pub struct TonemapConfig {
    pub contrast: f32,
}

impl Default for TonemapConfig {
    fn default() -> Self {
        Self { contrast: 1.0 }
    }
}

fn camera_exposure_multiplier(world: &World) -> f32 {
    world
        .get_resource::<CurrentRenderCameraOutput>()
        .map(|output| output.exposure_multiplier)
        .unwrap_or(1.0)
}

fn tonemap_params(world: &World, contrast: f32) -> TonemapParamsGpu {
    TonemapParamsGpu {
        exposure: camera_exposure_multiplier(world),
        contrast,
        _padding: glam::Vec2::ZERO,
    }
}

/// Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion.
pub struct TonemapFeature {
    config: TonemapConfig,
    params: StreamedBuffer,
}

impl TonemapFeature {
    pub fn new() -> Self {
        Self::with_config(TonemapConfig::default())
    }

    pub fn with_config(config: TonemapConfig) -> Self {
        Self {
            config,
            params: StreamedBuffer::new("tonemap_params", BufferUsages::UNIFORM),
        }
    }
}

impl Default for TonemapFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for TonemapFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::tonemap"
    }

    fn name(&self) -> &str {
        "Tonemap"
    }

    fn description(&self) -> &str {
        "Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let contrast = self.config.contrast;
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format;
        let params_stream = self.params.clone();

        graph.add_pass("tonemap", |b| {
            let input = if b.has_resource("color_graded_hdr") {
                "color_graded_hdr"
            } else if b.has_resource("bloomed_hdr") {
                "bloomed_hdr"
            } else {
                "hdr"
            };
            b.read(input);
            b.write_color_matching("ldr", ldr_format, input);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("tonemap: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&hdr_id) = res.resource_names.get(input) else {
                    tracing::warn!("tonemap: {input} resource not found");
                    return;
                };
                let Some(hdr_handle) = res.allocations.texture_handle(hdr_id) else {
                    tracing::warn!("tonemap: {input} texture handle missing");
                    return;
                };
                let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                    tracing::warn!("tonemap: {input} texture view failed");
                    return;
                };

                let params = tonemap_params(world, contrast);
                let Ok(params_buffer) =
                    res.gpu
                        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                            label: Some("tonemap_params"),
                            contents: &params.encode(),
                            usage: acacia_gpu::api::BufferUsages::UNIFORM,
                        })
                else {
                    tracing::warn!("tonemap: parameter buffer creation failed");
                    return;
                };

                let Ok(bind_group) =
                    res.gpu
                        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("tonemap_bg"),
                            layout: &fs_res.tonemap_bg_layout,
                            entries: &[
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 0,
                                    resource: acacia_gpu::api::BindingResource::TextureView(
                                        hdr_view,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 1,
                                    resource: acacia_gpu::api::BindingResource::Sampler(
                                        &fs_res.sampler,
                                    ),
                                },
                                acacia_gpu::api::BindGroupEntry {
                                    binding: 2,
                                    resource: params_buffer.as_entire_binding(),
                                },
                            ],
                        })
                else {
                    tracing::warn!("tonemap: bind group creation failed");
                    return;
                };

                let Some(pipeline) = fs_res.tonemap_pipeline_for(ldr_format) else {
                    tracing::warn!("tonemap: unsupported LDR format {ldr_format:?}");
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

#[cfg(test)]
#[path = "tests/tonemap/mod.rs"]
mod tests;
