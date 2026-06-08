use crate::device::GpuDevice;
use crate::error::GpuError;
use wgpu::TextureFormat;

/// Wraps `wgpu::Surface` for a window. Does NOT implement `Resource` because
/// it carries a `'window` lifetime (Resource requires `'static`). The windowing
/// integration crate (acacia-winit) will handle storage, likely via
/// `Arc<Window>` making `Surface<'static>`.
pub struct Surface<'window> {
    raw: wgpu::Surface<'window>,
    config: wgpu::SurfaceConfiguration,
}

impl<'window> Surface<'window> {
    pub fn new(
        gpu: &GpuDevice,
        target: impl Into<wgpu::SurfaceTarget<'window>>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        Self::new_with_usage(gpu, target, width, height, wgpu::TextureUsages::empty())
    }

    /// Like [`Surface::new`] but ORs `extra_usage` into the surface texture
    /// usage. Used to request `COPY_SRC` so a presented frame can be copied
    /// back to the CPU for headless capture; pass `TextureUsages::empty()` for
    /// the normal present-only path.
    pub fn new_with_usage(
        gpu: &GpuDevice,
        target: impl Into<wgpu::SurfaceTarget<'window>>,
        width: u32,
        height: u32,
        extra_usage: wgpu::TextureUsages,
    ) -> Result<Self, GpuError> {
        let raw = gpu.instance().create_surface(target)?;
        Self::from_raw(gpu, raw, width, height, extra_usage)
    }

    /// Creates a surface from raw platform handles.
    ///
    /// # Safety
    ///
    /// The caller must guarantee that the display and window handles in
    /// `target` remain valid until the returned surface is dropped.
    pub unsafe fn new_unsafe(
        gpu: &GpuDevice,
        target: wgpu::SurfaceTargetUnsafe,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        let raw = gpu.instance().create_surface_unsafe(target)?;
        Self::from_raw(gpu, raw, width, height, wgpu::TextureUsages::empty())
    }

    /// Wrap an externally-created `wgpu::Surface` that was already produced
    /// by the same `wgpu::Instance` the supplied `gpu` owns. The web boot
    /// path uses this so the canvas surface created before the device is
    /// reused as-is.
    pub fn from_existing(
        gpu: &GpuDevice,
        raw: wgpu::Surface<'window>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        Self::from_raw(gpu, raw, width, height, wgpu::TextureUsages::empty())
    }

    fn from_raw(
        gpu: &GpuDevice,
        raw: wgpu::Surface<'window>,
        width: u32,
        height: u32,
        extra_usage: wgpu::TextureUsages,
    ) -> Result<Self, GpuError> {
        let caps = raw.get_capabilities(gpu.adapter());
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| is_supported_frame_format(*f) && f.is_srgb())
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| is_supported_frame_format(*f))
            })
            .ok_or_else(|| GpuError::UnsupportedSurfaceFormat(format!("{:?}", caps.formats)))?;

        let present_mode = wgpu::PresentMode::AutoVsync;

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | extra_usage,
            format,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };

        raw.configure(gpu.device(), &config);

        Ok(Self { raw, config })
    }

    pub fn resize(&mut self, gpu: &GpuDevice, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.raw.configure(gpu.device(), &self.config);
        }
    }

    pub fn set_present_mode(&mut self, gpu: &GpuDevice, vsync: bool) {
        self.config.present_mode = if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        self.raw.configure(gpu.device(), &self.config);
    }

    pub fn acquire(&self) -> Result<wgpu::SurfaceTexture, wgpu::SurfaceError> {
        self.raw.get_current_texture()
    }

    pub fn format(&self) -> TextureFormat {
        self.config.format
    }
}

fn is_supported_frame_format(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Rgba8UnormSrgb
            | TextureFormat::Bgra8UnormSrgb
            | TextureFormat::Rgba8Unorm
            | TextureFormat::Bgra8Unorm
    )
}
