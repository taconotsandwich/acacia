use crate::backend::{ActiveBackend, BackendSurface, GpuBackend, SurfaceFrame, SurfaceParams};
use crate::device::GpuDevice;
use crate::error::GpuError;
use wgpu::TextureFormat;

/// Wraps the active backend's window surface. Does NOT implement `Resource`
/// because it carries a `'window` lifetime (Resource requires `'static`). The
/// windowing integration crate (acacia-winit) handles storage, via
/// `Arc<Window>` making `Surface<'static>`.
///
/// Creation, configuration, resize, and frame acquire/present all route
/// through the backend seam ([`crate::backend::GpuBackend`]); this type owns
/// the engine-side settings ([`SurfaceParams`]) and replays them into the
/// backend on every reconfigure.
pub struct Surface<'window> {
    raw: BackendSurface<'window>,
    params: SurfaceParams,
    format: TextureFormat,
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
        let raw = ActiveBackend::create_surface(gpu.instance(), target.into())?;
        Self::from_raw(gpu, raw, width, height, extra_usage)
    }

    /// Creates a surface from raw platform handles. A wgpu-era escape hatch
    /// that bypasses the backend seam's target type; no engine code calls it.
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

    /// Wrap an externally-created backend surface that was already produced
    /// by the same instance the supplied `gpu` owns. The surface-first boot
    /// path (`GpuDevice::new_async_with_surface`) uses this so the surface
    /// created before the device is reused as-is.
    pub fn from_existing(
        gpu: &GpuDevice,
        raw: BackendSurface<'window>,
        width: u32,
        height: u32,
    ) -> Result<Self, GpuError> {
        Self::from_raw(gpu, raw, width, height, wgpu::TextureUsages::empty())
    }

    fn from_raw(
        gpu: &GpuDevice,
        raw: BackendSurface<'window>,
        width: u32,
        height: u32,
        extra_usage: wgpu::TextureUsages,
    ) -> Result<Self, GpuError> {
        let params = SurfaceParams {
            width,
            height,
            vsync: true,
            extra_usage,
        };
        let format = ActiveBackend::configure_surface(&raw, gpu.adapter(), gpu.device(), &params)?;
        Ok(Self {
            raw,
            params,
            format,
        })
    }

    /// Reconfigure the swapchain from the current params. The backend's
    /// format choice is deterministic for a given adapter + surface, so this
    /// replay keeps the format chosen at creation; failure is impossible in
    /// practice and degrades to the acquire path reporting the stale
    /// swapchain.
    fn reconfigure(&mut self, gpu: &GpuDevice) {
        if let Ok(format) =
            ActiveBackend::configure_surface(&self.raw, gpu.adapter(), gpu.device(), &self.params)
        {
            self.format = format;
        }
    }

    pub fn resize(&mut self, gpu: &GpuDevice, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.params.width = width;
            self.params.height = height;
            self.reconfigure(gpu);
        }
    }

    pub fn set_present_mode(&mut self, gpu: &GpuDevice, vsync: bool) {
        self.params.vsync = vsync;
        self.reconfigure(gpu);
    }

    pub fn acquire(&self) -> Result<SurfaceFrame, <ActiveBackend as GpuBackend>::AcquireError> {
        ActiveBackend::acquire_frame(&self.raw)
    }

    /// Present an acquired frame. Consumes it: a frame is presented at most
    /// once.
    pub fn present(frame: SurfaceFrame) {
        ActiveBackend::present_frame(frame);
    }

    pub fn format(&self) -> TextureFormat {
        self.format
    }
}
