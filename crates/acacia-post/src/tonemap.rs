//! Fullscreen tone mapping feature.

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_ecs::World;
use acacia_gpu::StreamedBuffer;
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{f32_field, setting_f32};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{RenderTargetSettings, ResourceSizing};
use acacia_rhi::BufferUsages;

use crate::fullscreen::FullscreenPipelineRes;
use crate::setting_input::finite_setting;
use crate::uniforms::TonemapParamsGpu;
use crate::zone::{TonemapOverride, in_view};

/// Settings for fullscreen tone mapping. Exposure is not one of them: the
/// camera that renders the image applies it before light reaches `hdr`, and
/// the tone map reads the latest scene colour as it is. The zones that reach
/// a camera blend their [`TonemapOverride`] into them for its view.
#[derive(Debug, Clone)]
pub(crate) struct TonemapConfig {
    pub(crate) contrast: f32,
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
pub struct AcaciaTonemapFeature {
    config: TonemapConfig,
    params: StreamedBuffer,
}

impl AcaciaTonemapFeature {
    /// The feature with the settings a new `AcaciaTonemapFeatureAsset` saves.
    pub fn new() -> Self {
        Self::with_config(TonemapConfig::default())
    }

    pub(crate) fn with_config(config: TonemapConfig) -> Self {
        Self {
            config,
            params: StreamedBuffer::new("tonemap_params", BufferUsages::UNIFORM),
        }
    }

    /// How far the tone-mapped colours spread from mid grey; `1` leaves them.
    pub fn contrast(&self) -> f32 {
        self.config.contrast
    }

    /// Set how far the tone-mapped colours spread from mid grey. A negative
    /// value sets `0`; a value that is not finite changes nothing.
    pub fn set_contrast(&mut self, contrast: f32) {
        self.config.contrast = finite_setting(contrast, self.config.contrast, 0.0, f32::MAX);
    }

    /// The settings of the view being built: this feature's, layered with any
    /// per-camera overrides and then the view's spatial zones (`renderer <
    /// CameraRenderOverrides < Zone`).
    pub(crate) fn view_config(&self, world: &World) -> TonemapConfig {
        let mut base = self.config.clone();
        if let Some(overrides) = acacia_render::engine::current_camera_render_overrides(world)
            && let Some(SettingValue::Float(contrast)) = overrides.feature_setting(self.id(), "contrast")
            && contrast.is_finite()
            && *contrast >= 0.0
        {
            base.contrast = *contrast;
        }
        in_view(world, TonemapOverride::from_base(&base)).applied_to(base)
    }
}

impl Default for AcaciaTonemapFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaTonemapFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::tonemap"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        500
    }

    fn name(&self) -> &str {
        "Tonemap"
    }

    fn description(&self) -> &str {
        "Fullscreen ACES filmic tone mapping with linear-to-sRGB conversion"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let contrast = self.view_config(world).contrast;
            let ldr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .ldr_format;
            let params_stream = self.params.clone();

            graph.add_pass("tonemap", |b| {
                let input = b.read_scene_color();
                b.write_color_sized(
                    "ldr",
                    ldr_format,
                    ResourceSizing::Matching {
                        resource: input,
                        scale: 1.0,
                    },
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
                        tracing::warn!("tonemap: FullscreenPipelineRes missing");
                        return;
                    };

                    let Some(hdr_handle) = res.allocations.texture_handle(input) else {
                        tracing::warn!("tonemap: scene colour texture handle missing");
                        return;
                    };
                    let Ok(hdr_view) = res.textures.view(hdr_handle) else {
                        tracing::warn!("tonemap: scene colour texture view failed");
                        return;
                    };

                    let params = tonemap_params(contrast).encode();
                    let Ok(params_buffer) = params_stream.write(res.gpu, &params, |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    }) else {
                        tracing::warn!("tonemap: parameter buffer creation failed");
                        return;
                    };

                    let Ok(bind_group) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("tonemap_bg"),
                        layout: &fs_res.tonemap_bg_layout,
                        entries: &[
                            acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: acacia_gpu::api::BindingResource::TextureView(hdr_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 1,
                                resource: acacia_gpu::api::BindingResource::Sampler(&fs_res.sampler),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 2,
                                resource: params_buffer.as_entire_binding(),
                            },
                        ],
                    }) else {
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
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTonemapFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(self.id().to_owned(), vec![f32_field("contrast", 1.0, Some(0.0), None)])
            .expect("tone map settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = TonemapConfig {
            contrast: setting_f32(settings, "contrast")?,
        };
        Ok(())
    }

    fn handles_camera_override_settings(&self) -> bool {
        true
    }
}

#[cfg(test)]
#[path = "tests/tonemap/mod.rs"]
mod tests;
