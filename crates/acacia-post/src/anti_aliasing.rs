//! LDR anti-aliasing feature.
//!
//! The native slice implements a fullscreen FXAA-style filter. It reads the
//! canonical `ldr` slot and produces `anti_aliased_ldr` for downstream
//! compositing.

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{BindGroupLayout, RenderPipeline, ShaderModuleDescriptor};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer, api::ShaderArtifactPackage};
use acacia_render::RenderPassEvent;
use acacia_render::RenderTargetSettings;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{enum_field, f32_field, setting_enum, setting_f32, setting_u32, u32_field};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::{BufferUsages, TextureFormat};

use crate::fullscreen::{
    SingleFullscreenPipelineDesc, create_single_layout_fullscreen_pipeline, linear_sampler, texture_params_bind_group,
    texture_params_layout,
};
use crate::setting_input::finite_setting;
use crate::uniforms::AntiAliasingParamsGpu;

/// Anti-aliasing operating mode.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AntiAliasingMode {
    None,
    Fxaa,
}

/// The anti-aliasing option a game sets at runtime, such as from its options
/// menu, over the mode of each renderer's anti-aliasing feature. A mode left
/// `None` is the renderer's; one that is set replaces it for every camera
/// from the next frame drawn, under each camera's own overrides. It reaches
/// every renderer whose anti-aliasing feature is enabled, including one
/// authored with [`AntiAliasingMode::None`], and it smooths only their `ldr`
/// target before the composite: nothing a pass draws into the output itself
/// is smoothed. The engine saves none of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AntiAliasing {
    mode: Option<AntiAliasingMode>,
}

impl Resource for AntiAliasing {}

impl AntiAliasing {
    /// The anti-aliasing mode, or `None` for each renderer's.
    pub fn mode(&self) -> Option<AntiAliasingMode> {
        self.mode
    }

    /// Smooth edges with `mode`, or with each renderer's mode for `None`.
    pub fn set_mode(&mut self, mode: Option<AntiAliasingMode>) {
        crate::engine::apply_set_anti_aliasing_mode(self, mode);
    }
}

pub(crate) fn set_anti_aliasing_mode(target: &mut AntiAliasing, mode: Option<AntiAliasingMode>) {
    target.mode = mode;
}

/// Runtime settings for [`AcaciaAntiAliasingFeature`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AntiAliasingConfig {
    pub(crate) mode: AntiAliasingMode,
    pub(crate) quality: u32,
    pub(crate) sharpness: f32,
}

impl Default for AntiAliasingConfig {
    fn default() -> Self {
        Self {
            mode: AntiAliasingMode::Fxaa,
            quality: 2,
            sharpness: 0.2,
        }
    }
}

#[derive(Clone, Copy)]
struct AntiAliasingSettings {
    quality: u32,
    sharpness: f32,
}

impl AntiAliasingSettings {
    fn from_config(config: AntiAliasingConfig) -> Self {
        Self {
            quality: config.quality.clamp(1, 5),
            sharpness: config.sharpness.clamp(0.0, 1.0),
        }
    }
}

/// Fullscreen anti-aliasing render feature that produces `anti_aliased_ldr`.
pub struct AcaciaAntiAliasingFeature {
    config: AntiAliasingConfig,
    params: StreamedBuffer,
}

impl AcaciaAntiAliasingFeature {
    /// The feature with the settings a new `AcaciaAntiAliasingFeatureAsset` saves.
    pub fn new() -> Self {
        Self::with_config(AntiAliasingConfig::default())
    }

    pub(crate) fn with_config(config: AntiAliasingConfig) -> Self {
        Self {
            config,
            params: StreamedBuffer::new("anti_aliasing_params", BufferUsages::UNIFORM),
        }
    }

    #[cfg(test)]
    pub(crate) fn config(&self) -> AntiAliasingConfig {
        self.config
    }

    /// Which filter smooths the edges.
    pub fn mode(&self) -> AntiAliasingMode {
        self.config.mode
    }

    /// Set which filter smooths the edges.
    pub fn set_mode(&mut self, mode: AntiAliasingMode) {
        self.config.mode = mode;
    }

    /// How thoroughly the filter searches along an edge; the filter draws
    /// with `1` to `5`.
    pub fn quality(&self) -> u32 {
        self.config.quality
    }

    /// Set how thoroughly the filter searches along an edge.
    pub fn set_quality(&mut self, quality: u32) {
        self.config.quality = quality;
    }

    /// How much detail the filter keeps; the filter draws with `0` to `1`.
    pub fn sharpness(&self) -> f32 {
        self.config.sharpness
    }

    /// Set how much detail the filter keeps. A negative value sets `0`; a
    /// value that is not finite changes nothing.
    pub fn set_sharpness(&mut self, sharpness: f32) {
        self.config.sharpness = finite_setting(sharpness, self.config.sharpness, 0.0, f32::MAX);
    }

    /// The settings this feature draws the current view with: its own, the
    /// world's [`AntiAliasing`] mode over them, and the camera's overrides
    /// over those.
    pub(crate) fn view_config(&self, world: &World) -> AntiAliasingConfig {
        let mut base = self.config;
        if let Some(mode) = world.get_resource::<AntiAliasing>().and_then(|options| options.mode()) {
            base.mode = mode;
        }
        if let Some(overrides) = acacia_render::engine::current_camera_render_overrides(world) {
            if let Some(SettingValue::Enum(mode)) = overrides.feature_setting(self.id(), "mode") {
                base.mode = if *mode == 0 {
                    AntiAliasingMode::None
                } else {
                    AntiAliasingMode::Fxaa
                };
            }
            if let Some(SettingValue::UInt(quality)) = overrides.feature_setting(self.id(), "quality") {
                base.quality = *quality;
            }
            if let Some(SettingValue::Float(sharpness)) = overrides.feature_setting(self.id(), "sharpness")
                && sharpness.is_finite()
                && *sharpness >= 0.0
            {
                base.sharpness = *sharpness;
            }
            if let Some(enabled) = overrides.feature_enabled(self.id()) {
                base.mode = if enabled {
                    AntiAliasingMode::Fxaa
                } else {
                    AntiAliasingMode::None
                };
            }
        }
        base
    }
}

impl Default for AcaciaAntiAliasingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaAntiAliasingFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::anti_aliasing"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterUI)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Anti-Aliasing"
    }

    fn description(&self) -> &str {
        "Applies fullscreen FXAA to the LDR target before compositing"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let config = self.view_config(world);
            if config.mode == AntiAliasingMode::None {
                return;
            }

            let ldr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .ldr_format;
            let settings = AntiAliasingSettings::from_config(config);
            let shader_package = crate::shader_package::fixed(world, "anti_aliasing");
            let params_stream = self.params.clone();

            graph.add_pass("anti_aliasing", |b| {
                let ldr_id = b.read("ldr");
                b.write_color_matching("anti_aliased_ldr", ldr_format, "ldr");
                b.set_execute(move |ctx, res| {
                    let Some(ldr_handle) = res.allocations.texture_handle(ldr_id) else {
                        tracing::warn!("anti_aliasing: ldr texture handle missing");
                        return;
                    };
                    let Ok(ldr_view) = res.textures.view(ldr_handle) else {
                        tracing::warn!("anti_aliasing: ldr texture view failed");
                        return;
                    };

                    let Some(shader_package) = shader_package.as_ref() else {
                        tracing::warn!("anti_aliasing: baked shader package missing");
                        return;
                    };
                    let Ok(sampler) = linear_sampler(res.gpu, "anti_aliasing_sampler") else {
                        return;
                    };
                    let input = res.textures.texture(ldr_handle).unwrap();
                    let params = AntiAliasingParamsGpu {
                        texel_size: [1.0 / input.width() as f32, 1.0 / input.height() as f32].into(),
                        quality: settings.quality as f32,
                        sharpness: settings.sharpness,
                    };
                    let Ok(params_buffer) = params_stream.write(res.gpu, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    }) else {
                        return;
                    };
                    let Ok(bind_group_layout) = texture_params_layout(res.gpu, "anti_aliasing_bgl") else {
                        return;
                    };
                    let Ok(bind_group) = texture_params_bind_group(
                        res.gpu,
                        "anti_aliasing_bg",
                        &bind_group_layout,
                        ldr_view,
                        &sampler,
                        &params_buffer,
                    ) else {
                        return;
                    };
                    let Ok(pipeline) = render_pipeline(
                        res.gpu,
                        "anti_aliasing_pipeline",
                        &bind_group_layout,
                        ldr_format,
                        "fs_fxaa",
                        shader_package,
                    ) else {
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaAntiAliasingFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("anti_aliased_ldr".into())]
    }

    fn draws_in_output(&self, world: &World) -> bool {
        self.view_config(world).mode != AntiAliasingMode::None
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                enum_field("mode", 1, &["None", "Fxaa"]),
                u32_field("quality", 2, 0, None),
                f32_field("sharpness", 0.2, Some(0.0), None),
            ],
        )
        .expect("anti-aliasing settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = AntiAliasingConfig {
            mode: match setting_enum(settings, "mode")? {
                0 => AntiAliasingMode::None,
                _ => AntiAliasingMode::Fxaa,
            },
            quality: setting_u32(settings, "quality")?,
            sharpness: setting_f32(settings, "sharpness")?,
        };
        Ok(())
    }

    fn handles_camera_override_settings(&self) -> bool {
        true
    }
}

fn render_pipeline(
    gpu: &GpuDevice,
    label: &'static str,
    bind_group_layout: &BindGroupLayout,
    target_format: TextureFormat,
    fragment_entry: &'static str,
    shader_package: &ShaderArtifactPackage,
) -> Result<RenderPipeline, GpuError> {
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("anti_aliasing_shader"),
        package: shader_package,
    })?;
    create_single_layout_fullscreen_pipeline(
        gpu,
        SingleFullscreenPipelineDesc {
            label,
            bind_group_layout,
            module: &shader_module,
            fragment_entry,
            target_format,
            blend: None,
            sample_count: 1,
        },
    )
}

#[cfg(test)]
#[path = "tests/anti_aliasing/mod.rs"]
mod tests;
