//! The GPU backend seam: the compile-enforced socket where a graphics API
//! implementation plugs into the engine.
//!
//! [`GpuBackend`] names every boot and present chokepoint the engine drives:
//! instance creation, adapter selection, device+queue acquisition, surface
//! creation/configuration, and frame acquire/present. Exactly one implementor
//! exists today — [`wgpu::WgpuBackend`] — selected statically through
//! [`ActiveBackend`], so every call is a direct monomorphized function call
//! with zero dynamic dispatch anywhere, including the per-frame
//! acquire/present path.
//!
//! Scope: the seam covers WHERE a backend plugs in, not the whole GPU API.
//! Everything past boot — buffers, textures, pipelines, encoders, bind
//! groups — stays typed to the active backend's API ([`GpuDevice`]'s
//! accessors hand out `wgpu` handles directly). A future hand-written
//! backend (metal-rs / ash) replaces those types wholesale as part of the
//! renderer rewrite; this trait is the checklist of engine-driven entry
//! points such a backend must provide, and swapping [`ActiveBackend`]
//! surfaces every remaining API leak as a compile error at the seam.
//!
//! [`GpuDevice`]: crate::device::GpuDevice

pub mod wgpu;

use crate::error::GpuError;

/// The statically selected backend implementation. Every engine call site
/// routes through this alias; retargeting the engine to another backend
/// starts by pointing it at a different implementor.
pub type ActiveBackend = self::wgpu::WgpuBackend;

/// The active backend's window-attached surface handle.
pub type BackendSurface<'window> = <ActiveBackend as GpuBackend>::Surface<'window>;

/// The active backend's acquired swapchain frame.
pub type SurfaceFrame = <ActiveBackend as GpuBackend>::Frame;

/// The active backend's frame-acquisition error.
pub type AcquireError = <ActiveBackend as GpuBackend>::AcquireError;

/// Engine-owned surface settings handed to [`GpuBackend::configure_surface`].
/// The backend translates these into its own swapchain configuration; the
/// remaining choices (frame format, alpha compositing, frame latency) are
/// backend policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceParams {
    /// Surface width in physical pixels. Never zero once configured.
    pub width: u32,
    /// Surface height in physical pixels. Never zero once configured.
    pub height: u32,
    /// Vertical sync: `true` selects the backend's vsync presentation mode,
    /// `false` its lowest-latency mode.
    pub vsync: bool,
    /// Extra texture usages ORed into the swapchain texture usage beyond
    /// render-attachment. Headless frame capture requests `COPY_SRC` here;
    /// the normal present path leaves it empty.
    pub extra_usage: ::wgpu::TextureUsages,
}

/// Boot and present chokepoints a GPU backend must provide.
///
/// Methods are associated functions (no `&self`): a backend is a stateless
/// strategy whose state lives entirely in the handle types it mints. The
/// `async` selection/request methods run once at boot (natively driven by
/// `pollster::block_on`, on web by the browser event loop), never per frame.
#[allow(async_fn_in_trait)] // statically dispatched, boot-time only; no Send bound needed
pub trait GpuBackend {
    /// Graphics API entry object; enumerates adapters and mints surfaces.
    type Instance: Clone;
    /// One physical device candidate.
    type Adapter: Clone;
    /// Logical device every GPU object is created from.
    type Device: Clone;
    /// Submission queue paired with [`Self::Device`].
    type Queue: Clone;
    /// Window (or canvas) handle a surface is created from.
    type SurfaceTarget<'window>;
    /// A window-attached presentation surface.
    type Surface<'window>;
    /// One acquired swapchain image: rendered to, then presented exactly once.
    type Frame;
    /// Frame acquisition failure (outdated/lost/timed-out swapchain).
    type AcquireError: std::error::Error;

    /// Create the API instance. Infallible: instance creation cannot fail in
    /// any supported backend; devices without usable drivers surface as
    /// adapter selection failures instead.
    fn create_instance() -> Self::Instance;

    /// Select the physical adapter to drive the engine, optionally
    /// constrained to one compatible with `compatible_surface`.
    async fn select_adapter(
        instance: &Self::Instance,
        compatible_surface: Option<&Self::Surface<'_>>,
    ) -> Result<Self::Adapter, GpuError>;

    /// Open the logical device and its submission queue, applying the
    /// backend's feature and limit policy.
    async fn request_device(
        adapter: &Self::Adapter,
    ) -> Result<(Self::Device, Self::Queue), GpuError>;

    /// Create an unconfigured presentation surface for `target`.
    fn create_surface<'window>(
        instance: &Self::Instance,
        target: Self::SurfaceTarget<'window>,
    ) -> Result<Self::Surface<'window>, GpuError>;

    /// Configure (or reconfigure, on resize/vsync change) a surface's
    /// swapchain and return the frame format the backend chose.
    fn configure_surface(
        surface: &Self::Surface<'_>,
        adapter: &Self::Adapter,
        device: &Self::Device,
        params: &SurfaceParams,
    ) -> Result<::wgpu::TextureFormat, GpuError>;

    /// Acquire the next swapchain frame.
    fn acquire_frame(surface: &Self::Surface<'_>) -> Result<Self::Frame, Self::AcquireError>;

    /// Present an acquired frame. Consumes it: a frame is presented at most
    /// once.
    fn present_frame(frame: Self::Frame);
}
