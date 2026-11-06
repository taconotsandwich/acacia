//! Fullscreen tone mapping feature.

use acacia_ecs::World;
use acacia_gpu::{BufferUsages, StreamedBuffer};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::fullscreen::FullscreenPipelineRes;
use crate::uniforms::TonemapParamsGpu;
use crate::zone::{TonemapOverride, in_view};

/// Settings for fullscreen tone mapping. Exposure is not one of them: the
/// camera that renders the image applies it before light reaches `hdr`, and
/// the tone map reads the latest scene colour as it is. The zones that reach
/// a camera blend their [`TonemapOverride`] into them for its view.
#[derive(Debug, Clone)]
pub struct TonemapConfig {
    pub contrast: f32,
}

impl Default for TonemapConfig {
    fn default() -> Self {
        Self { contrast: 1.0 }
    }
}

fn tonemap_params(contrast: f32) -> TonemapParamsGpu {
    TonemapParamsGpu {
        contrast,
        _padding0: 0.0,
        _padding1: glam::Vec2::ZERO,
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

    /// The settings of the view being built: this feature's, with the tone
    /// mapping of the view's zones blended in.
    pub(crate) fn view_config(&self, world: &World) -> TonemapConfig {
        in_view(world, TonemapOverride::inherit(&self.config)).applied_to(self.config.clone())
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
        let contrast = self.view_config(world).contrast;
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format;
        let params_stream = self.params.clone();

        graph.add_pass("tonemap", |b| {
            let input = b.read_scene_color();
            b.write_color_matching("ldr", ldr_format, &input);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                    tracing::warn!("tonemap: FullscreenPipelineRes missing");
                    return;
                };

                let Some(&hdr_id) = res.resource_names.get(input.as_str()) else {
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

                let params = tonemap_params(contrast).encode();
                let Ok(params_buffer) = params_stream.write(res.gpu, &params, |buffer, bytes| {
                    ctx.write_buffer(buffer, 0, bytes);
                }) else {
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
