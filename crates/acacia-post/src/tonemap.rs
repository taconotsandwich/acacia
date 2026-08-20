//! Fullscreen tone mapping feature.

use acacia_ecs::World;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::{RenderGraph, RenderTargetSettings};

use crate::fullscreen::FullscreenPipelineRes;

/// Settings for fullscreen tone mapping.
#[derive(Debug, Clone)]
pub struct TonemapConfig {
    pub exposure: f32,
    pub contrast: f32,
}

impl Default for TonemapConfig {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            contrast: 1.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TonemapParamsGpu {
    exposure: f32,
    contrast: f32,
    _padding: [f32; 2],
}

fn camera_exposure_multiplier(world: &World) -> f32 {
    world
        .get_resource::<CurrentRenderCameraOutput>()
        .map(|output| output.exposure_multiplier)
        .unwrap_or(1.0)
}

fn tonemap_params(world: &World, exposure: f32, contrast: f32) -> TonemapParamsGpu {
    TonemapParamsGpu {
        exposure: exposure * camera_exposure_multiplier(world),
        contrast,
        _padding: [0.0; 2],
    }
}

/// Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion.
pub struct TonemapFeature {
    config: TonemapConfig,
}

impl TonemapFeature {
    pub fn new() -> Self {
        Self {
            config: TonemapConfig::default(),
        }
    }

    pub fn with_config(config: TonemapConfig) -> Self {
        Self { config }
    }
}

impl Default for TonemapFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for TonemapFeature {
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
        let exposure = self.config.exposure;
        let contrast = self.config.contrast;
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("tonemap", |b| {
            let input = if b.has_resource("color_graded_hdr") {
                "color_graded_hdr"
            } else if b.has_resource("bloomed_hdr") {
                "bloomed_hdr"
            } else {
                "hdr"
            };
            b.read(input);
            b.write_color("ldr", ldr_format);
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

                let params = tonemap_params(world, exposure, contrast);
                let Ok(params_buffer) =
                    res.gpu
                        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                            label: Some("tonemap_params"),
                            contents: bytemuck::bytes_of(&params),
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
mod tests {
    use super::*;

    #[test]
    fn tonemap_feature_requires_hdr_produces_ldr() {
        let feature = TonemapFeature::new();
        assert!(feature
            .requires()
            .contains(&PipelineSlot::Color("hdr".into())));
        assert!(feature
            .produces()
            .contains(&PipelineSlot::Color("ldr".into())));
    }

    #[test]
    fn tonemap_params_gpu_layout() {
        assert_eq!(std::mem::size_of::<TonemapParamsGpu>(), 16);
    }

    #[test]
    fn tonemap_params_use_current_camera_output_exposure() {
        let mut world = World::new();
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: acacia_render::camera::CameraClearMode::SolidColor,
            clears_color: true,
            clears_depth: true,
            draws_skybox: false,
            exposure_multiplier: 0.25,
        });

        let params = tonemap_params(&world, 2.0, 0.75);

        assert_eq!(params.exposure, 0.5);
        assert_eq!(params.contrast, 0.75);
    }
}
