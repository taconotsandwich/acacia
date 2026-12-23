use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use acacia_app::ColorSpace;
use acacia_rhi::{
    CompositeAlphaMode, ObjectHandle, PresentMode, SharedSurfaceTarget, SurfaceCapabilities, SurfaceConfiguration,
    SurfaceDescriptor, TextureFormat, TextureUsages, WindowSurfaceTarget,
};

use crate::api::Texture;
use crate::device::GpuDevice;
use crate::error::GpuError;

/// How a surface composites its alpha channel against whatever is behind the
/// window. This is the window's compositing intent, not a capability: the
/// configured [`CompositeAlphaMode`] is picked from what the surface actually
/// advertises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceAlpha {
    /// Present the surface as fully opaque. The compositor may ignore the
    /// swapchain's alpha channel, so nothing behind the window shows through.
    Opaque,
    /// Blend the surface over the desktop using its alpha channel.
    Transparent,
}

impl SurfaceAlpha {
    /// The alpha intent of a window whose descriptor requests transparency.
    #[must_use]
    pub const fn from_transparency(transparent: bool) -> Self {
        if transparent { Self::Transparent } else { Self::Opaque }
    }
}

pub struct Surface {
    owner: Arc<dyn acacia_rhi::RhiDevice>,
    raw: acacia_rhi::SurfaceHandle,
    capabilities: SurfaceCapabilities,
    configuration: SurfaceConfiguration,
    presentation_registry: SurfacePresentationRegistry,
}

pub(crate) type SurfacePresentationRegistry =
    Arc<Mutex<HashMap<acacia_rhi::TextureHandle, acacia_rhi::SurfaceFrameHandle>>>;

pub struct SurfaceFrame {
    owner: Arc<dyn acacia_rhi::RhiDevice>,
    raw: Option<acacia_rhi::SurfaceFrame>,
    pub texture: Texture,
    pub suboptimal: bool,
    presentation_registry: SurfacePresentationRegistry,
}

impl Surface {
    pub fn new<T>(gpu: &GpuDevice, target: Arc<T>, width: u32, height: u32) -> Result<Self, GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        Self::new_with_usage(
            gpu,
            target,
            width,
            height,
            TextureUsages::empty(),
            SurfaceAlpha::Opaque,
            ColorSpace::Linear,
            acacia_app::PresentMode::On,
        )
    }

    /// A surface over `target` that presents in `present_mode`, or in the
    /// next mode [`acacia_app::PresentMode`] lists for it when the surface
    /// lacks that one.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_usage<T>(
        gpu: &GpuDevice,
        target: Arc<T>,
        width: u32,
        height: u32,
        extra_usage: TextureUsages,
        alpha: SurfaceAlpha,
        color_space: ColorSpace,
        present_mode: acacia_app::PresentMode,
    ) -> Result<Self, GpuError>
    where
        T: WindowSurfaceTarget + 'static,
    {
        Self::from_target(
            gpu,
            SharedSurfaceTarget::new(target),
            width,
            height,
            extra_usage,
            alpha,
            color_space,
            present_mode,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_target(
        gpu: &GpuDevice,
        target: SharedSurfaceTarget,
        width: u32,
        height: u32,
        extra_usage: TextureUsages,
        alpha: SurfaceAlpha,
        color_space: ColorSpace,
        present_mode: acacia_app::PresentMode,
    ) -> Result<Self, GpuError> {
        let raw = gpu.raw_device().create_surface(SurfaceDescriptor {
            label: Some("Acacia surface".to_string()),
            target,
        })?;
        Self::configure_new(gpu, raw, width, height, extra_usage, alpha, color_space, present_mode)
    }

    /// Configure `raw`, a surface the device has just made, and own it: one
    /// that cannot be configured is destroyed.
    #[allow(clippy::too_many_arguments)]
    fn configure_new(
        gpu: &GpuDevice,
        raw: acacia_rhi::SurfaceHandle,
        width: u32,
        height: u32,
        extra_usage: TextureUsages,
        alpha: SurfaceAlpha,
        color_space: ColorSpace,
        present_mode: acacia_app::PresentMode,
    ) -> Result<Self, GpuError> {
        let owner = gpu.raw_device().clone();
        let capabilities = match owner.surface_capabilities(raw) {
            Ok(capabilities) => capabilities,
            Err(error) => {
                let _ = owner.destroy(ObjectHandle::Surface(raw));
                return Err(error.into());
            }
        };
        let configuration = match surface_configuration(
            &capabilities,
            width,
            height,
            present_mode,
            extra_usage,
            alpha,
            color_space,
        ) {
            Ok(configuration) => configuration,
            Err(error) => {
                let _ = owner.destroy(ObjectHandle::Surface(raw));
                return Err(error);
            }
        };
        if let Err(error) = owner.configure_surface(raw, &configuration) {
            let _ = owner.destroy(ObjectHandle::Surface(raw));
            return Err(error.into());
        }
        Ok(Self {
            owner,
            raw,
            capabilities,
            configuration,
            presentation_registry: gpu.surface_presentation_registry(),
        })
    }

    pub fn resize(&mut self, _gpu: &GpuDevice, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let previous = (self.configuration.width, self.configuration.height);
        self.configuration.width = width;
        self.configuration.height = height;
        if self.owner.configure_surface(self.raw, &self.configuration).is_err() {
            self.configuration.width = previous.0;
            self.configuration.height = previous.1;
        }
    }

    /// Present in `mode` from the next frame, or in the next mode
    /// [`acacia_app::PresentMode`] lists for it when the surface lacks that
    /// one. A surface that fails to reconfigure keeps its mode.
    pub fn set_present_mode(&mut self, _gpu: &GpuDevice, mode: acacia_app::PresentMode) -> Result<(), GpuError> {
        let mode = select_present_mode(&self.capabilities, mode)?;
        let previous = self.configuration.present_mode;
        self.configuration.present_mode = mode;
        if let Err(error) = self.owner.configure_surface(self.raw, &self.configuration) {
            self.configuration.present_mode = previous;
            return Err(error.into());
        }
        Ok(())
    }

    pub fn acquire(&self, waker: &Waker) -> Result<Poll<SurfaceFrame>, GpuError> {
        let Poll::Ready(frame) = self.owner.acquire_surface_frame(self.raw, waker)? else {
            return Ok(Poll::Pending);
        };
        let texture = Texture::from_surface(
            frame.texture,
            self.owner.clone(),
            acacia_rhi::Extent3d {
                width: frame.info.width,
                height: frame.info.height,
                depth_or_array_layers: 1,
            },
            frame.info.format,
            self.configuration.usage,
        );
        let suboptimal = frame.info.suboptimal;
        Ok(Poll::Ready(SurfaceFrame {
            owner: self.owner.clone(),
            raw: Some(frame),
            texture,
            suboptimal,
            presentation_registry: self.presentation_registry.clone(),
        }))
    }

    pub fn present(mut frame: SurfaceFrame) -> Result<(), GpuError> {
        let raw = frame.raw.take().expect("surface frame is consumed exactly once");
        frame.unregister_submission_presentation(&raw);
        frame.owner.present_surface_frame(raw).map_err(Into::into)
    }

    pub fn discard(mut frame: SurfaceFrame) -> Result<(), GpuError> {
        let raw = frame.raw.take().expect("surface frame is consumed exactly once");
        frame.unregister_submission_presentation(&raw);
        frame.owner.discard_surface_frame(raw).map_err(Into::into)
    }

    #[must_use]
    pub fn format(&self) -> TextureFormat {
        self.configuration.format
    }

    /// The usage the surface is configured with, which every frame it gives
    /// carries.
    #[must_use]
    pub fn usage(&self) -> TextureUsages {
        self.configuration.usage
    }

    /// The usages the surface can be configured with.
    #[must_use]
    pub fn supported_usage(&self) -> TextureUsages {
        self.capabilities.usages
    }

    /// Reconfigure the surface so the frames it gives from now on also carry
    /// `usage`. A surface that does not support it, or fails to reconfigure,
    /// keeps its configuration and reports the error.
    pub fn add_usage(&mut self, usage: TextureUsages) -> Result<(), GpuError> {
        let previous = self.configuration.usage;
        let Some(widened) = widened_usage(previous, self.capabilities.usages, usage)? else {
            return Ok(());
        };
        self.configuration.usage = widened;
        if let Err(error) = self.owner.configure_surface(self.raw, &self.configuration) {
            self.configuration.usage = previous;
            return Err(error.into());
        }
        Ok(())
    }
}

/// The usage a surface configured with `configured` takes to also carry
/// `usage`: none when it already does, an error when `supported` lacks it.
fn widened_usage(
    configured: TextureUsages,
    supported: TextureUsages,
    usage: TextureUsages,
) -> Result<Option<TextureUsages>, GpuError> {
    if configured.contains(usage) {
        return Ok(None);
    }
    if !supported.contains(configured | usage) {
        return Err(GpuError::UnsupportedSurfaceFormat(format!(
            "requested usage {usage:?} is unavailable"
        )));
    }
    Ok(Some(configured | usage))
}

impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.owner.destroy(ObjectHandle::Surface(self.raw));
    }
}

impl Drop for SurfaceFrame {
    fn drop(&mut self) {
        if let Some(frame) = self.raw.take() {
            self.unregister_submission_presentation(&frame);
            let _ = self.owner.discard_surface_frame(frame);
        }
    }
}

impl SurfaceFrame {
    /// Request that the next GPU submission referencing this frame's texture
    /// schedule presentation as part of that native submission.
    pub fn schedule_present_with_submission(&self) {
        let frame = self.raw.as_ref().expect("surface frame is consumed exactly once");
        self.presentation_registry
            .lock()
            .unwrap()
            .insert(frame.texture, frame.token);
    }

    fn unregister_submission_presentation(&self, frame: &acacia_rhi::SurfaceFrame) {
        let mut registry = self.presentation_registry.lock().unwrap();
        if registry.get(&frame.texture) == Some(&frame.token) {
            registry.remove(&frame.texture);
        }
    }
}

fn surface_configuration(
    capabilities: &SurfaceCapabilities,
    width: u32,
    height: u32,
    present_mode: acacia_app::PresentMode,
    extra_usage: TextureUsages,
    alpha: SurfaceAlpha,
    color_space: ColorSpace,
) -> Result<SurfaceConfiguration, GpuError> {
    let usage = TextureUsages::RENDER_ATTACHMENT | extra_usage;
    if !capabilities.usages.contains(usage) {
        return Err(GpuError::UnsupportedSurfaceFormat(format!(
            "requested usage {usage:?} is unavailable"
        )));
    }
    let format = surface_format(&capabilities.formats, color_space)
        .ok_or_else(|| GpuError::UnsupportedSurfaceFormat("no format".to_string()))?;
    let alpha_preferences: &[CompositeAlphaMode] = match alpha {
        SurfaceAlpha::Transparent => &[
            CompositeAlphaMode::Premultiplied,
            CompositeAlphaMode::PostMultiplied,
            CompositeAlphaMode::Auto,
        ],
        SurfaceAlpha::Opaque => &[CompositeAlphaMode::Opaque, CompositeAlphaMode::Auto],
    };
    let alpha_mode = alpha_preferences
        .iter()
        .copied()
        .find(|mode| capabilities.alpha_modes.contains(mode))
        .or_else(|| capabilities.alpha_modes.first().copied())
        .ok_or_else(|| GpuError::UnsupportedSurfaceFormat("no alpha mode".to_string()))?;
    Ok(SurfaceConfiguration {
        usage,
        format,
        width: width.max(1),
        height: height.max(1),
        present_mode: select_present_mode(capabilities, present_mode)?,
        alpha_mode,
        desired_maximum_frame_latency: capabilities.max_frame_latency.unwrap_or(2).clamp(1, 2),
        view_formats: Vec::new(),
    })
}

/// The swapchain format for a surface that blends in `color_space`. Linear
/// keeps an sRGB format: the GPU decodes to linear before blending and encodes
/// on write. Gamma takes the same layout without sRGB, so blending works on
/// encoded values and the shaders encode what they write. A surface that
/// offers no such format stays sRGB.
fn surface_format(formats: &[TextureFormat], color_space: ColorSpace) -> Option<TextureFormat> {
    let linear = formats
        .iter()
        .copied()
        .find(|format| format.is_srgb())
        .or_else(|| formats.first().copied())?;
    let gamma = match linear {
        TextureFormat::Bgra8UnormSrgb => TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba8UnormSrgb => TextureFormat::Rgba8Unorm,
        other => other,
    };
    Some(match color_space {
        ColorSpace::Gamma if formats.contains(&gamma) => gamma,
        _ => linear,
    })
}

/// The first of `mode`'s presentation modes the surface offers, in the order
/// [`acacia_app::PresentMode`] documents. Every list holds `Fifo`, which
/// every surface offers.
fn select_present_mode(
    capabilities: &SurfaceCapabilities,
    mode: acacia_app::PresentMode,
) -> Result<PresentMode, GpuError> {
    let preferences: &[PresentMode] = match mode {
        acacia_app::PresentMode::Off => &[
            PresentMode::Immediate,
            PresentMode::Mailbox,
            PresentMode::FifoRelaxed,
            PresentMode::Fifo,
        ],
        acacia_app::PresentMode::Adaptive => &[PresentMode::FifoRelaxed, PresentMode::Fifo],
        acacia_app::PresentMode::Mailbox => &[
            PresentMode::Mailbox,
            PresentMode::Immediate,
            PresentMode::FifoRelaxed,
            PresentMode::Fifo,
        ],
        // `On`, and any mode this renderer does not know: wait for refresh.
        _ => &[PresentMode::Fifo, PresentMode::FifoRelaxed],
    };
    preferences
        .iter()
        .copied()
        .find(|mode| capabilities.present_modes.contains(mode))
        .ok_or_else(|| GpuError::UnsupportedSurfaceFormat("no presentation mode".to_string()))
}

#[cfg(test)]
#[path = "tests/surface/mod.rs"]
mod tests;
