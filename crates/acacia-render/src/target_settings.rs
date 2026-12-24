use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_rhi::{GraphicsCapabilities, TextureFormat, TextureFormatFeatures};

use crate::frame_target::FrameTarget;

/// Native-backed render target settings shared by graph allocation and pipeline
/// descriptor creation. In a world with a device they hold the sample count
/// the device draws: the engine lowers one it lacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderTargetSettings {
    pub render_scale: f32,
    pub hdr_format: TextureFormat,
    pub ldr_format: TextureFormat,
    pub depth_format: TextureFormat,
    pub sample_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum RenderTargetSettingsError {
    #[error("render_scale must be finite and greater than zero, found {render_scale}")]
    InvalidRenderScale { render_scale: f32 },
    #[error("sample_count must be one of 1, 2, 4, or 8, found {sample_count}")]
    InvalidSampleCount { sample_count: u32 },
}

impl RenderTargetSettings {
    pub fn validate(&self) -> Result<(), RenderTargetSettingsError> {
        if !self.render_scale.is_finite() || self.render_scale <= 0.0 {
            return Err(RenderTargetSettingsError::InvalidRenderScale {
                render_scale: self.render_scale,
            });
        }
        if !matches!(self.sample_count, 1 | 2 | 4 | 8) {
            return Err(RenderTargetSettingsError::InvalidSampleCount {
                sample_count: self.sample_count,
            });
        }
        Ok(())
    }

    /// The extent of the targets drawn for a `width` x `height` output: the
    /// output scaled by `render_scale`, at least one pixel a side. A scale
    /// that would take a side past `max_dimension`, the widest texture the
    /// device draws, is lowered until the wider side is that wide, both
    /// sides alike, so the output's aspect ratio stays.
    pub fn scaled_extent(&self, width: u32, height: u32, max_dimension: u32) -> (u32, u32) {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid render target settings: {error}"));
        let (width, height) = (width.max(1) as f32, height.max(1) as f32);
        let max_dimension = max_dimension.max(1) as f32;
        let scale = self.render_scale.min(max_dimension / width.max(height));
        let side = |length: f32| (length * scale).round().clamp(1.0, max_dimension) as u32;
        (side(width), side(height))
    }

    pub fn sample_count(&self) -> u32 {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid render target settings: {error}"));
        self.sample_count
    }

    /// These settings with the highest sample count not above theirs that
    /// the device with `capabilities` draws each of their formats with. One
    /// sample is always drawn.
    pub(crate) fn supported_by(&self, capabilities: &GraphicsCapabilities) -> Self {
        let features = [self.hdr_format, self.ldr_format, self.depth_format].map(|format| {
            capabilities
                .formats
                .iter()
                .find(|supported| supported.format == format)
                .map_or(TextureFormatFeatures::empty(), |supported| supported.features)
        });
        Self {
            sample_count: supported_sample_count(self.sample_count, &features),
            ..*self
        }
    }
}

/// The highest of 8, 4 and 2 samples not above `asked` that every format
/// with the `formats` features draws, or else 1.
pub(crate) fn supported_sample_count(asked: u32, formats: &[TextureFormatFeatures]) -> u32 {
    [
        (8, TextureFormatFeatures::MULTISAMPLE_X8),
        (4, TextureFormatFeatures::MULTISAMPLE_X4),
        (2, TextureFormatFeatures::MULTISAMPLE_X2),
    ]
    .into_iter()
    .find(|(count, feature)| *count <= asked && formats.iter().all(|format| format.contains(*feature)))
    .map_or(1, |(count, _)| count)
}

/// The widest texture the world's device draws, or no bound without one.
pub(crate) fn device_max_dimension(world: &World) -> u32 {
    world
        .get_resource::<GpuDevice>()
        .map_or(u32::MAX, |gpu| gpu.limits().max_texture_dimension_2d)
}

/// What [`fit_render_target_to_device`] last did: the settings it left in
/// the world, and the asked settings and render scale it last logged as
/// lowered, so each is logged once.
#[derive(Default)]
struct DeviceRenderTarget {
    fitted: Option<RenderTargetSettings>,
    lowered: Option<RenderTargetSettings>,
    lowered_scale: Option<u32>,
}

impl Resource for DeviceRenderTarget {}

/// Lower the world's render target settings to what its device draws once
/// they change: a sample count the device lacks for one of their formats
/// becomes the highest below it that the device has, so every reader of the
/// settings, the pipelines and their warm-up among them, draws with that
/// count. Whoever set the settings, `Graphics` or the render pipeline
/// settings, keeps the count it asked for. It runs after each engine writer
/// of the settings, every `EarlyUpdate` for a device that came later, and
/// before pipeline warm-up. Logs once a lowered count, and once a render
/// scale that the frame target's size takes past the widest texture the
/// device draws, which [`RenderTargetSettings::scaled_extent`] lowers.
pub(crate) fn fit_render_target_to_device(world: &mut World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().map(|settings| *settings) else {
        return;
    };
    if settings.validate().is_err() {
        return;
    }
    let mut state = world.remove_resource::<DeviceRenderTarget>().unwrap_or_default();
    let device = world.get_resource::<GpuDevice>().map(|gpu| {
        let fitted = if state.fitted == Some(settings) {
            settings
        } else {
            settings.supported_by(gpu.capabilities())
        };
        (fitted, gpu.limits().max_texture_dimension_2d)
    });
    let Some((fitted, max_dimension)) = device else {
        world.insert_resource(state);
        return;
    };
    if fitted.sample_count < settings.sample_count && state.lowered != Some(settings) {
        tracing::warn!(
            "the device draws the render target formats with at most {} samples, so the frame draws with {} of \
             the {} asked",
            fitted.sample_count,
            fitted.sample_count,
            settings.sample_count
        );
        state.lowered = Some(settings);
    }
    if fitted != settings {
        world.insert_resource(fitted);
    }
    state.fitted = Some(fitted);
    let output = world
        .get_resource::<FrameTarget>()
        .map(|target| (target.width.max(1), target.height.max(1)));
    if let Some((width, height)) = output {
        let (drawn_width, drawn_height) = fitted.scaled_extent(width, height, max_dimension);
        let lowered = (drawn_width, drawn_height) != fitted.scaled_extent(width, height, u32::MAX);
        let scale = fitted.render_scale.to_bits();
        if lowered && state.lowered_scale != Some(scale) {
            tracing::warn!(
                "the device draws textures {max_dimension} texels wide at most, so render scale {} draws the \
                 {width}x{height} output at {drawn_width}x{drawn_height}",
                fitted.render_scale
            );
        }
        state.lowered_scale = lowered.then_some(scale);
    }
    world.insert_resource(state);
}

impl Default for RenderTargetSettings {
    fn default() -> Self {
        Self {
            render_scale: 1.0,
            hdr_format: TextureFormat::Rgba16Float,
            ldr_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: TextureFormat::Depth32Float,
            sample_count: 1,
        }
    }
}

impl Resource for RenderTargetSettings {}

#[cfg(test)]
#[path = "tests/target_settings/mod.rs"]
mod tests;
