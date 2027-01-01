//! `Graphics`, the frame-wide graphics options a game sets at runtime, such
//! as from its options menu, over what its render pipeline settings and
//! quality level author. The engine saves none of them.

use acacia_ecs::{Resource, World};

use crate::CameraRenderers;
use crate::config::{RenderConfigError, RenderTargetConfig, render_target_settings_from_config};
use crate::settings::AcaciaRenderPipelineAsset;
use crate::target_settings::RenderTargetSettings;

/// How many samples multisample anti-aliasing takes of each pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MsaaSampleCount {
    One = 1,
    Two = 2,
    Four = 4,
    Eight = 8,
}

/// Curated GPU resource and compute dispatch limits reported by the active
/// graphics device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GraphicsDeviceLimits {
    pub max_texture_dimension_1d: u32,
    pub max_texture_dimension_2d: u32,
    pub max_texture_dimension_3d: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_sampled_textures_per_shader_stage: u32,
    pub max_samplers_per_shader_stage: u32,
    pub max_storage_buffers_per_shader_stage: u32,
    pub max_storage_textures_per_shader_stage: u32,
    pub max_uniform_buffers_per_shader_stage: u32,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub min_uniform_buffer_offset_alignment: u32,
    pub min_storage_buffer_offset_alignment: u32,
    pub max_buffer_size: u64,
    pub max_vertex_buffers: u32,
    pub max_vertex_attributes: u32,
    pub max_vertex_buffer_array_stride: u32,
    pub max_color_attachments: u32,
    pub max_compute_workgroup_storage_size: u32,
    pub max_compute_workgroup_size_x: u32,
    pub max_compute_workgroup_size_y: u32,
    pub max_compute_workgroup_size_z: u32,
    pub max_compute_invocations_per_workgroup: u32,
    pub max_compute_workgroups_per_dimension: u32,
}

/// A graphics option or operation error returned by [`Graphics`] calls.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum GraphicsError {
    #[error("render scale must be finite and greater than zero, found {render_scale}")]
    InvalidRenderScale { render_scale: f32 },
    #[error("brightness must be finite and greater than zero, found {brightness}")]
    InvalidBrightness { brightness: f32 },
    #[error("blit source texture reference is nil")]
    NilBlitSource,
    #[error("blit source and destination must not name the same render texture")]
    SameBlitTarget,
    #[error("blit source texture handle is not live")]
    StaleBlitSource,
    #[error("blit destination render texture handle is not live")]
    StaleBlitDestination,
    #[error("blit source texture asset is not loaded")]
    BlitAssetNotLoaded,
    #[error("blit source or destination texture format or sample count is not supported")]
    UnsupportedBlitTexture,
    #[error("graphics operation requires {0}")]
    MissingResource(&'static str),
    #[error("graphics blit draw could not run on the GPU device")]
    GpuUnavailable,
    #[error("the camera renderers are not assembled, so they have no quality levels")]
    RenderersNotAssembled,
    #[error("quality level {level} does not exist; the renderers have {count} quality levels")]
    UnknownQualityLevel { level: usize, count: usize },
}

/// The graphics options the cameras of the frame draw with. A render
/// scale or sample count left `None` is the one the render pipeline
/// settings and the quality level the cameras draw at give; one that is set
/// replaces it, at every quality level, from the start of the next frame.
/// The render scale and sample count reach only part of the output, and
/// their setters say what they leave; the brightness reaches all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Graphics {
    render_scale: Option<f32>,
    msaa_sample_count: Option<MsaaSampleCount>,
    brightness: f32,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            render_scale: None,
            msaa_sample_count: None,
            brightness: 1.0,
        }
    }
}

impl Resource for Graphics {}

impl Graphics {
    /// The scale of the cameras' render targets against their outputs, or
    /// `None` when the render pipeline settings choose it.
    pub fn render_scale(&self) -> Option<f32> {
        self.render_scale
    }

    /// Draw the cameras' viewport-sized targets at `render_scale` times
    /// their outputs' size, or at the scale the render pipeline settings
    /// choose for `None`; a renderer's composite brings them to the output's
    /// size. Targets sized to the output, the output among them, keep its
    /// size, and scene captures draw at `1`. A scale that sizes a target
    /// past the widest texture the device draws is drawn lowered to that
    /// width, keeping the output's aspect, and the getter keeps the scale
    /// set. Refuses a scale that is not finite or not above zero.
    pub fn set_render_scale(&mut self, render_scale: Option<f32>) -> Result<(), GraphicsError> {
        let render_scale = check_set_render_scale(self, render_scale)?;
        apply_set_render_scale(self, render_scale);
        Ok(())
    }

    /// The multisample count of the cameras' render targets, or `None` when
    /// the render pipeline settings choose it.
    pub fn msaa_sample_count(&self) -> Option<MsaaSampleCount> {
        self.msaa_sample_count
    }

    /// Draw the cameras with `msaa_sample_count` samples a pixel, or with
    /// the count the render pipeline settings choose for `None`. Only the
    /// targets a pass draws together with the graph's depth take the
    /// samples: passes without depth, such as a 2D renderer's sprites and
    /// the screen overlay UI, draw single-sampled. A count the device lacks
    /// for a render target format is drawn as the highest it has below it,
    /// down to one sample, and the getter keeps the count set.
    pub fn set_msaa_sample_count(&mut self, msaa_sample_count: Option<MsaaSampleCount>) {
        apply_set_msaa_sample_count(self, msaa_sample_count);
    }

    /// The brightness each frame a player sees is shown at: `1` shows it as
    /// drawn.
    pub fn brightness(&self) -> f32 {
        self.brightness
    }

    /// Show each frame a player sees brighter or darker: from the next
    /// frame, the output stage raises each colour of the finished frame of
    /// a window, the editor's game view or a test target to the power
    /// `1 / brightness`, so black and white stay and the mid-tones lift
    /// above `1` and fall below it. It reaches everything drawn into the
    /// frame, every camera, overlay, 2D light and pass alike, once; render
    /// textures, editor viewports and thumbnails are drawn as they are.
    /// Refuses a brightness that is not finite or not above zero.
    pub fn set_brightness(&mut self, brightness: f32) -> Result<(), GraphicsError> {
        let brightness = check_set_brightness(self, brightness)?;
        apply_set_brightness(self, brightness);
        Ok(())
    }

    /// `config` with the render scale and sample count these options set in
    /// place of its own.
    pub(crate) fn render_target_over(&self, config: RenderTargetConfig) -> RenderTargetConfig {
        RenderTargetConfig {
            render_scale: self.render_scale.or(config.render_scale),
            sample_count: self.msaa_sample_count.map(|count| count as u32).or(config.sample_count),
            ..config
        }
    }

    fn render_target_options(&self) -> (Option<f32>, Option<MsaaSampleCount>) {
        (self.render_scale, self.msaa_sample_count)
    }
}

/// The render scale [`Graphics::set_render_scale`] sets for `render_scale`.
pub fn check_set_render_scale(_current: &Graphics, render_scale: Option<f32>) -> Result<Option<f32>, GraphicsError> {
    match render_scale {
        Some(scale) if !scale.is_finite() || scale <= 0.0 => {
            Err(GraphicsError::InvalidRenderScale { render_scale: scale })
        }
        scale => Ok(scale),
    }
}

/// The brightness [`Graphics::set_brightness`] sets for `brightness`.
pub fn check_set_brightness(_current: &Graphics, brightness: f32) -> Result<f32, GraphicsError> {
    if brightness.is_finite() && brightness > 0.0 {
        Ok(brightness)
    } else {
        Err(GraphicsError::InvalidBrightness { brightness })
    }
}

pub fn apply_set_render_scale(target: &mut Graphics, render_scale: Option<f32>) {
    target.render_scale = render_scale;
}

pub fn apply_set_msaa_sample_count(target: &mut Graphics, msaa_sample_count: Option<MsaaSampleCount>) {
    target.msaa_sample_count = msaa_sample_count;
}

pub fn apply_set_brightness(target: &mut Graphics, brightness: f32) {
    target.brightness = brightness;
}

/// Map a numeric sample count (`1`, `2`, `4`, `8`) to [`MsaaSampleCount`].
pub const fn msaa_sample_count_from_u32(samples: u32) -> Option<MsaaSampleCount> {
    match samples {
        1 => Some(MsaaSampleCount::One),
        2 => Some(MsaaSampleCount::Two),
        4 => Some(MsaaSampleCount::Four),
        8 => Some(MsaaSampleCount::Eight),
        _ => None,
    }
}

/// Convert RHI [`acacia_rhi::GraphicsLimits`] into the script-facing
/// [`GraphicsDeviceLimits`] without exposing `acacia-rhi` in the script closure.
pub const fn graphics_device_limits_from_rhi(limits: &acacia_rhi::GraphicsLimits) -> GraphicsDeviceLimits {
    GraphicsDeviceLimits {
        max_texture_dimension_1d: limits.max_texture_dimension_1d,
        max_texture_dimension_2d: limits.max_texture_dimension_2d,
        max_texture_dimension_3d: limits.max_texture_dimension_3d,
        max_texture_array_layers: limits.max_texture_array_layers,
        max_bind_groups: limits.max_bind_groups,
        max_bindings_per_bind_group: limits.max_bindings_per_bind_group,
        max_sampled_textures_per_shader_stage: limits.max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage: limits.max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage: limits.max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage: limits.max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage: limits.max_uniform_buffers_per_shader_stage,
        max_uniform_buffer_binding_size: limits.max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
        min_uniform_buffer_offset_alignment: limits.min_uniform_buffer_offset_alignment,
        min_storage_buffer_offset_alignment: limits.min_storage_buffer_offset_alignment,
        max_buffer_size: limits.max_buffer_size,
        max_vertex_buffers: limits.max_vertex_buffers,
        max_vertex_attributes: limits.max_vertex_attributes,
        max_vertex_buffer_array_stride: limits.max_vertex_buffer_array_stride,
        max_color_attachments: limits.max_color_attachments,
        max_compute_workgroup_storage_size: limits.max_compute_workgroup_storage_size,
        max_compute_workgroup_size_x: limits.max_compute_workgroup_size[0],
        max_compute_workgroup_size_y: limits.max_compute_workgroup_size[1],
        max_compute_workgroup_size_z: limits.max_compute_workgroup_size[2],
        max_compute_invocations_per_workgroup: limits.max_compute_invocations_per_workgroup,
        max_compute_workgroups_per_dimension: limits.max_compute_workgroups_per_dimension,
    }
}

/// `config` with the world's graphics options laid over it.
pub(crate) fn with_graphics_options(world: &World, config: RenderTargetConfig) -> RenderTargetConfig {
    match world.get_resource::<Graphics>() {
        Some(graphics) => graphics.render_target_over(config),
        None => config,
    }
}

/// The render scale and sample count of the [`Graphics`] the world's render
/// target settings were last built from.
#[derive(Default)]
struct AppliedGraphicsTarget((Option<f32>, Option<MsaaSampleCount>));

impl Resource for AppliedGraphicsTarget {}

/// Build the render target settings again once the render scale or sample
/// count of [`Graphics`] changed, from the render pipeline settings at the
/// quality level the cameras draw at with the options laid over them, so a
/// change takes effect from the start of the frame after it was set. A
/// world without render pipeline settings builds them from the defaults.
pub(crate) fn apply_graphics_options(world: &mut World) {
    let Some(options) = world
        .get_resource::<Graphics>()
        .map(|graphics| graphics.render_target_options())
    else {
        return;
    };
    let applied = world
        .get_resource::<AppliedGraphicsTarget>()
        .map(|applied| applied.0)
        .unwrap_or_default();
    if applied == options {
        return;
    }
    match authored_render_target(world) {
        Ok(settings) => {
            world.insert_resource(settings);
            world.insert_resource(AppliedGraphicsTarget(options));
        }
        Err(error) => {
            tracing::error!("graphics options left the render target as it was: {error}");
            world.insert_resource(AppliedGraphicsTarget(options));
        }
    }
}

fn authored_render_target(world: &World) -> Result<RenderTargetSettings, RenderConfigError> {
    let level = world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.assembled_quality_level());
    let config = world
        .get_resource::<AcaciaRenderPipelineAsset>()
        .map(|asset| asset.render_target_at(level))
        .unwrap_or_default();
    render_target_settings_from_config(&with_graphics_options(world, config))
}

#[cfg(test)]
#[path = "tests/graphics/mod.rs"]
mod tests;
