use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;

use crate::error::GpuError;

/// Owns the wgpu instance, adapter, device, and queue. Inserted as
/// `Res<GpuDevice>` during `GpuPlugin::build()`. Never mutated after init.
pub struct GpuDevice {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    limits: wgpu::Limits,
    features: wgpu::Features,
    device_lost: Arc<AtomicBool>,
    /// Serializes `push_error_scope` / `pop_error_scope` pairs so they don't
    /// interleave when multiple threads share a single device (e.g. tests).
    error_scope_lock: Mutex<()>,
}

impl Resource for GpuDevice {}

impl GpuDevice {
    pub fn new(compatible_surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError> {
        // Native uses PRIMARY backends; web uses BROWSER_WEBGPU + GL to cover
        // both WebGPU and WebGL2 fallbacks. WebGL is required for older
        // headless browsers (Chrome headless in particular lacks WebGPU by
        // default on most CI surfaces today).
        #[cfg(not(target_arch = "wasm32"))]
        let backends = wgpu::Backends::PRIMARY;
        #[cfg(target_arch = "wasm32")]
        let backends = wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });

        // Reject software renderers (e.g. lavapipe, SwiftShader) which are
        // extremely slow and burn CPU. Prefer discrete/integrated hardware.
        let adapter = Self::select_adapter(&instance, compatible_surface)?;

        let info = adapter.get_info();
        tracing::info!(
            "GPU adapter: {} ({:?}, {:?})",
            info.name,
            info.device_type,
            info.backend,
        );

        let device_lost = Arc::new(AtomicBool::new(false));
        let device_lost_clone = device_lost.clone();

        let requested_features = Self::required_features() | Self::optional_features(&adapter);

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia"),
                required_features: requested_features,
                required_limits: Self::required_limits(&adapter),
                ..Default::default()
            },
            None,
        ))?;

        device.set_device_lost_callback(move |_reason, _msg| {
            device_lost_clone.store(true, Ordering::Release);
        });

        Ok(Self {
            limits: device.limits(),
            features: requested_features,
            instance,
            adapter,
            device,
            queue,
            device_lost,
            error_scope_lock: Mutex::new(()),
        })
    }

    /// Construct a `GpuDevice` from previously-acquired wgpu parts. The web
    /// runtime uses this because adapter selection on wasm32 must happen
    /// asynchronously after the canvas exists, so `GpuDevice::new`'s
    /// `pollster::block_on` path cannot be used. Caller-supplied parts must
    /// have been issued together by a single `wgpu::Instance`.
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
            error_scope_lock: Mutex::new(()),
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

    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    pub fn poll_wait(&self) {
        self.device.poll(wgpu::Maintain::Wait);
    }

    /// Poll the device to completion, then destroy it. Used by test cleanup
    /// to prevent intermittent SIGSEGV during process exit.
    pub fn poll_and_destroy(&self) {
        self.poll_wait();
        self.device.destroy();
    }

    /// Lock that serializes `push_error_scope`/`pop_error_scope` pairs.
    pub fn error_scope_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.error_scope_lock.lock().unwrap()
    }

    /// Native: enumerate adapters, prefer discrete > integrated > other,
    /// reject software fallback. Wasm32: take whatever the browser provides.
    #[cfg(not(target_arch = "wasm32"))]
    fn select_adapter(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<wgpu::Adapter, GpuError> {
        let hint_adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface,
                force_fallback_adapter: false,
            }));

        match hint_adapter {
            Some(a) if a.get_info().device_type != wgpu::DeviceType::Cpu => Ok(a),
            _ => {
                let mut all: Vec<wgpu::Adapter> =
                    instance.enumerate_adapters(wgpu::Backends::PRIMARY);
                all.sort_by_key(|a| match a.get_info().device_type {
                    wgpu::DeviceType::DiscreteGpu => 0,
                    wgpu::DeviceType::IntegratedGpu => 1,
                    wgpu::DeviceType::VirtualGpu => 2,
                    wgpu::DeviceType::Other => 3,
                    wgpu::DeviceType::Cpu => 4,
                });
                all.into_iter()
                    .find(|a| a.get_info().device_type != wgpu::DeviceType::Cpu)
                    .ok_or(GpuError::NoAdapter)
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn select_adapter(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<wgpu::Adapter, GpuError> {
        // `enumerate_adapters` is not available on wasm. The browser exposes
        // exactly one adapter selection — WebGPU's `navigator.gpu.requestAdapter`
        // or a WebGL2 context. `request_adapter` is the only API.
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface,
            force_fallback_adapter: false,
        }))
        .ok_or(GpuError::NoAdapter)
    }

    /// Returns the minimum set of features always required by the engine.
    fn required_features() -> wgpu::Features {
        wgpu::Features::empty()
    }

    /// Returns optional features requested when the adapter advertises them.
    fn optional_features(adapter: &wgpu::Adapter) -> wgpu::Features {
        let mut features = wgpu::Features::empty();
        let supported = adapter.features();
        for feature in [
            wgpu::Features::TIMESTAMP_QUERY,
            wgpu::Features::TEXTURE_COMPRESSION_BC,
            wgpu::Features::TEXTURE_COMPRESSION_ETC2,
            wgpu::Features::TEXTURE_COMPRESSION_ASTC,
        ] {
            if supported.contains(feature) {
                features |= feature;
            }
        }
        features
    }

    fn required_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
        let adapter_limits = adapter.limits();
        let adapter_max_bind_groups = adapter_limits.max_bind_groups;
        let mut limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits);
        limits.max_bind_groups = limits.max_bind_groups.max(5).min(adapter_max_bind_groups);
        limits
    }
}

#[cfg(test)]
mod tests {
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn headless_init_or_skip() {
        let Some(gpu) = try_init_gpu() else { return };
        assert!(!gpu.is_device_lost());
    }

    #[test]
    fn device_lost_starts_false() {
        let Some(gpu) = try_init_gpu() else { return };
        assert!(!gpu.is_device_lost());
    }

    #[test]
    fn adapter_info_non_empty() {
        let Some(gpu) = try_init_gpu() else { return };
        let info = gpu.adapter_info();
        assert!(!info.name.is_empty());
    }
}
