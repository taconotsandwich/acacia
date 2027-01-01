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
    /// the device with `capabilities` draws each of their formats and each
    /// of the `registered` ones with. One sample is always drawn.
    pub(crate) fn supported_by(&self, capabilities: &GraphicsCapabilities, registered: &[TextureFormat]) -> Self {
        if self.sample_count == 1 {
            return *self;
        }
        let features: Vec<_> = [self.hdr_format, self.ldr_format, self.depth_format]
            .iter()
            .chain(registered)
            .map(|format| {
                capabilities
                    .formats
                    .iter()
                    .find(|supported| supported.format == *format)
                    .map_or(TextureFormatFeatures::empty(), |supported| supported.features)
            })
            .collect();
        Self {
            sample_count: supported_sample_count(self.sample_count, &features),
            ..*self
        }
    }
}

/// The fixed formats passes attach beside the frame's depth, and so draw
/// with the sample count of [`RenderTargetSettings`]: the G-buffer's integer
/// formats, motion and the like. A device can have fewer sample counts for
/// these than for the formats of the settings, so the count is fitted to
/// them too. A plugin registers the formats its passes attach.
#[derive(Default)]
pub struct MultisampledTargetFormats(Vec<TextureFormat>);

impl MultisampledTargetFormats {
    /// Register `formats` in `world`, each once.
    pub fn register(world: &mut World, formats: impl IntoIterator<Item = TextureFormat>) {
        let mut registered = world.remove_resource::<Self>().unwrap_or_default();
        for format in formats {
            if !registered.0.contains(&format) {
                registered.0.push(format);
            }
        }
        world.insert_resource(registered);
    }

    /// The registered formats, in the order they were registered.
    pub fn formats(&self) -> &[TextureFormat] {
        &self.0
    }
}

impl Resource for MultisampledTargetFormats {}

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

/// What [`fit_render_target_to_device`] last logged: the sample count
/// lowering and, while a render scale stays lowered, the device limit it was
/// logged as lowered at, so a game that moves its render scale every frame is
/// not told every frame.
#[derive(Default)]
struct DeviceRenderTarget {
    lowered_count: Option<SampleCountLowering>,
    scale_lowered_at: Option<u32>,
}

impl Resource for DeviceRenderTarget {}

/// What decides a lowered sample count: the count asked, the count drawn
/// and the formats drawn with it, and not the render scale beside them.
#[derive(Clone, Copy, PartialEq)]
struct SampleCountLowering {
    asked: u32,
    drawn: u32,
    formats: [TextureFormat; 3],
}

impl DeviceRenderTarget {
    /// `settings` with the sample count a device with `capabilities` draws
    /// their formats and the `registered` ones with. Logs a lowered count once for each count asked, count drawn and
    /// formats. Logs a render scale that takes the `output` past
    /// `max_dimension`, the widest texture the device draws, when it starts
    /// to be lowered, and again only once it fitted in between or the limit
    /// changed.
    fn fit(
        &mut self,
        settings: RenderTargetSettings,
        capabilities: &GraphicsCapabilities,
        registered: &[TextureFormat],
        max_dimension: u32,
        output: Option<(u32, u32)>,
    ) -> RenderTargetSettings {
        let fitted = settings.supported_by(capabilities, registered);
        let lowering = SampleCountLowering {
            asked: settings.sample_count,
            drawn: fitted.sample_count,
            formats: [settings.hdr_format, settings.ldr_format, settings.depth_format],
        };
        if lowering.drawn < lowering.asked && self.lowered_count != Some(lowering) {
            tracing::warn!(
                "the device draws the render target formats with at most {} samples, so the frame draws with {} of \
                 the {} asked",
                lowering.drawn,
                lowering.drawn,
                lowering.asked
            );
            self.lowered_count = Some(lowering);
        }
        if let Some((width, height)) = output {
            let (drawn_width, drawn_height) = fitted.scaled_extent(width, height, max_dimension);
            let lowered = (drawn_width, drawn_height) != fitted.scaled_extent(width, height, u32::MAX);
            if lowered && self.scale_lowered_at != Some(max_dimension) {
                tracing::warn!(
                    "the device draws textures {max_dimension} texels wide at most, so render scale {} draws the \
                     {width}x{height} output at {drawn_width}x{drawn_height}",
                    fitted.render_scale
                );
            }
            self.scale_lowered_at = lowered.then_some(max_dimension);
        }
        fitted
    }
}

/// Lower the world's render target settings to what its device draws once
/// they change: a sample count the device lacks for one of their formats, or
/// of the [`MultisampledTargetFormats`], becomes the highest below it that the device has, so every reader of the
/// settings, the pipelines and their warm-up among them, draws with that
/// count. Whoever set the settings, `Graphics` or the render pipeline
/// settings, keeps the count it asked for. It runs after each engine writer
/// of the settings, every `EarlyUpdate` for a device that came later, and
/// before pipeline warm-up. Logs a lowered count, and a render scale that
/// the frame target's size takes past the widest texture the device draws,
/// which [`RenderTargetSettings::scaled_extent`] lowers, once each while
/// what lowers it stays.
pub(crate) fn fit_render_target_to_device(world: &mut World) {
    let Some(settings) = world.get_resource::<RenderTargetSettings>().map(|settings| *settings) else {
        return;
    };
    if settings.validate().is_err() {
        return;
    }
    let output = world
        .get_resource::<FrameTarget>()
        .map(|target| (target.width.max(1), target.height.max(1)));
    let mut state = world.remove_resource::<DeviceRenderTarget>().unwrap_or_default();
    let fitted = world.get_resource::<GpuDevice>().map(|gpu| {
        let registered = world.get_resource::<MultisampledTargetFormats>();
        let registered = registered
            .as_deref()
            .map_or(&[][..], MultisampledTargetFormats::formats);
        state.fit(
            settings,
            gpu.capabilities(),
            registered,
            gpu.limits().max_texture_dimension_2d,
            output,
        )
    });
    world.insert_resource(state);
    if let Some(fitted) = fitted
        && fitted != settings
    {
        world.insert_resource(fitted);
    }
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
