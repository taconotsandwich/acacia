use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;

use crate::backend::{ActiveBackend, GpuBackend};
use crate::error::GpuError;
use crate::surface::Surface;

/// Fixed capacity of bindless `binding_array<texture_2d<f32>>` declarations
/// (spec task #15). The device raises `max_sampled_textures_per_shader_stage`
/// to fit this when `TEXTURE_BINDING_ARRAY` is supported, and the material
/// crate's bindless registry uses the same value for its array + layout, so the
/// limit and the declared array size can never drift.
pub const BINDLESS_TEXTURE_ARRAY_SIZE: u32 = 64;

/// Holds shareable wgpu instance, adapter, device, and queue handles. Inserted
/// as `Res<GpuDevice>` during `GpuPlugin::build()`. Never mutated after init.
///
/// Boot flows through the backend seam ([`ActiveBackend`]); everything past
/// boot hands out the backend's handles directly (see `crate::backend` for the
/// seam's scope).
#[derive(Clone)]
pub struct GpuDevice {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    limits: wgpu::Limits,
    features: wgpu::Features,
    device_lost: Arc<AtomicBool>,
    /// Serializes `push_error_scope` / scope `.pop()` pairs so they don't
    /// interleave when multiple threads share a single device (e.g. tests).
    error_scope_lock: Arc<Mutex<()>>,
}

impl Resource for GpuDevice {}

impl GpuDevice {
    pub fn new(compatible_surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async(compatible_surface))
    }

    pub async fn new_async(
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, GpuError> {
        let instance = ActiveBackend::create_instance();
        let adapter = ActiveBackend::select_adapter(&instance, compatible_surface).await?;
        let (device, queue) = ActiveBackend::request_device(&adapter).await?;
        Ok(Self::from_parts(instance, adapter, device, queue))
    }

    pub async fn new_async_with_surface<'window>(
        target: impl Into<wgpu::SurfaceTarget<'window>>,
        width: u32,
        height: u32,
    ) -> Result<(Self, Surface<'window>), GpuError> {
        let instance = ActiveBackend::create_instance();
        let raw_surface = ActiveBackend::create_surface(&instance, target.into())?;
        let adapter = ActiveBackend::select_adapter(&instance, Some(&raw_surface)).await?;
        let (device, queue) = ActiveBackend::request_device(&adapter).await?;
        let gpu = Self::from_parts(instance, adapter, device, queue);
        let surface = Surface::from_existing(&gpu, raw_surface, width, height)?;
        Ok((gpu, surface))
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn new_async_with_html_canvas(
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<(Self, Surface<'static>), GpuError> {
        Self::new_async_with_surface(wgpu::SurfaceTarget::Canvas(canvas), width, height).await
    }

    /// Construct a `GpuDevice` from previously-acquired wgpu parts. The boot
    /// constructors above funnel through this after driving the backend seam;
    /// external callers that create the adapter/device/queue themselves may
    /// also use it. Caller-supplied parts must have been issued together by a
    /// single `wgpu::Instance`.
    pub fn from_parts(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Self {
        let device_lost = Arc::new(AtomicBool::new(false));
        let device_lost_clone = device_lost.clone();
        device.set_device_lost_callback(move |_reason, _msg| {
            device_lost_clone.store(true, Ordering::Release);
        });
        let limits = device.limits();
        let features = device.features();
        Self {
            limits,
            features,
            instance,
            adapter,
            device,
            queue,
            device_lost,
            error_scope_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn limits(&self) -> &wgpu::Limits {
        &self.limits
    }

    pub fn features(&self) -> wgpu::Features {
        self.features
    }

    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.adapter.get_info()
    }

    pub fn submit(&self, commands: wgpu::CommandBuffer) {
        self.queue.submit(std::iter::once(commands));
    }

    /// Whether the adapter supports GPU timestamp queries.
    pub fn supports_timestamp_queries(&self) -> bool {
        self.features.contains(wgpu::Features::TIMESTAMP_QUERY)
    }

    /// Whether the device enabled multiview render passes (and the
    /// `@builtin(view_index)` shader builtin). Required to render to an array
    /// target's layers in a single pass.
    pub fn supports_multiview(&self) -> bool {
        self.features.contains(wgpu::Features::MULTIVIEW)
    }

    /// Whether the device enabled the `f16` shader type (`enable f16;`).
    /// Post-processing compute kernels use this to run precision-tolerant
    /// intermediate ALU in half precision (faster/lower-power on Apple Silicon),
    /// falling back to an f32 variant when this returns `false`.
    pub fn supports_f16(&self) -> bool {
        self.features.contains(wgpu::Features::SHADER_F16)
    }

    /// Whether indexed multi-draw indirect calls may be issued.
    ///
    /// In wgpu 28, fixed-count multi-draw indirect is gated by the adapter's
    /// downlevel indirect-execution flag rather than a device feature bit.
    pub fn supports_multi_draw_indirect(&self) -> bool {
        self.adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION)
    }

    /// Whether the device can sample `texture_depth_cube_array` with a
    /// `sampler_comparison`, both required by the deferred-lighting
    /// `HAS_SHADOWS` shader variants (point-light shadow cube arrays + PCF
    /// comparison sampling). The iOS Simulator and some low-end GPUs lack the
    /// `CUBE_ARRAY_TEXTURES` / `COMPARISON_SAMPLERS` downlevel flags; on those
    /// the engine skips building the shadow lighting variants and renders point
    /// lights without shadows. Real iOS devices and desktop Metal advertise both.
    pub fn supports_cube_array_shadows(&self) -> bool {
        let flags = self.adapter.get_downlevel_capabilities().flags;
        flags.contains(wgpu::DownlevelFlags::CUBE_ARRAY_TEXTURES)
            && flags.contains(wgpu::DownlevelFlags::COMPARISON_SAMPLERS)
    }

    /// Whether count-buffer variants of multi-draw indirect calls are enabled.
    pub fn supports_multi_draw_indirect_count(&self) -> bool {
        self.features
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT)
    }

    /// The maximum number of views (contiguous array layers) a single multiview
    /// render pass may target. Empirically below the 32-bit mask ceiling on some
    /// adapters (e.g. 8 on Apple/Metal), so multiview passes must keep their
    /// `view_count` at or under this cap.
    pub fn max_multiview_view_count(&self) -> u32 {
        self.limits.max_multiview_view_count
    }

    /// Required byte alignment for a uniform buffer binding's offset. Offsets
    /// passed to `BufferBinding`/dynamic bind groups must be a multiple of this
    /// (256 on most adapters). Used to stride per-light uniform sub-ranges.
    pub fn min_uniform_buffer_offset_alignment(&self) -> u32 {
        self.limits.min_uniform_buffer_offset_alignment
    }

    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    pub fn poll_wait(&self) {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
    }

    /// Poll the device to completion, then destroy it. Used by test cleanup
    /// to prevent intermittent SIGSEGV during process exit.
    pub fn poll_and_destroy(&self) {
        self.poll_wait();
        self.device.destroy();
    }

    /// Lock that serializes `push_error_scope` / scope `.pop()` pairs.
    pub fn error_scope_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.error_scope_lock.lock().unwrap()
    }
}

#[cfg(test)]
mod tests;
