use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;

use crate::error::GpuError;
use crate::surface::Surface;

/// Fixed capacity of bindless `binding_array<texture_2d<f32>>` declarations
/// (spec task #15). The device raises `max_sampled_textures_per_shader_stage`
/// to fit this when `TEXTURE_BINDING_ARRAY` is supported, and the material
/// crate's bindless registry uses the same value for its array + layout, so the
/// limit and the declared array size can never drift.
pub const BINDLESS_TEXTURE_ARRAY_SIZE: u32 = 64;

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
    /// Serializes `push_error_scope` / scope `.pop()` pairs so they don't
    /// interleave when multiple threads share a single device (e.g. tests).
    error_scope_lock: Mutex<()>,
}

impl Resource for GpuDevice {}

impl GpuDevice {
    pub fn new(compatible_surface: Option<&wgpu::Surface<'_>>) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_async(compatible_surface))
    }

    pub async fn new_async(
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, GpuError> {
        let instance = Self::new_instance();
        let adapter = Self::select_adapter_async(&instance, compatible_surface).await?;
        Self::new_with_instance_and_adapter(instance, adapter).await
    }

    pub async fn new_async_with_surface<'window>(
        target: impl Into<wgpu::SurfaceTarget<'window>>,
        width: u32,
        height: u32,
    ) -> Result<(Self, Surface<'window>), GpuError> {
        let instance = Self::new_instance();
        let raw_surface = instance.create_surface(target)?;
        let adapter = Self::select_adapter_async(&instance, Some(&raw_surface)).await?;
        let gpu = Self::new_with_instance_and_adapter(instance, adapter).await?;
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

    fn new_instance() -> wgpu::Instance {
        let backends = wgpu::Backends::PRIMARY;

        // Validation layers are not packaged in the APK, and the emulator's
        // guest Vulkan driver (`vulkan.ranchu.so`) segfaults inside
        // `vkSetDebugUtilsObjectNameEXT` when wgpu labels objects, so disable
        // the debug/validation instance flags on Android. Every other platform
        // keeps wgpu's build-config default (validation on in debug builds).
        #[cfg(target_os = "android")]
        let flags = wgpu::InstanceFlags::empty();
        #[cfg(not(target_os = "android"))]
        let flags = wgpu::InstanceFlags::default();

        wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            flags,
            ..Default::default()
        })
    }

    async fn new_with_instance_and_adapter(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
    ) -> Result<Self, GpuError> {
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

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("acacia"),
                required_features: requested_features,
                required_limits: Self::required_limits(&adapter),
                ..Default::default()
            })
            .await?;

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

    /// Construct a `GpuDevice` from previously-acquired wgpu parts, for callers
    /// that create the adapter/device/queue themselves (e.g. when a surface
    /// must exist first) rather than going through `GpuDevice::new`'s
    /// `pollster::block_on` path. Caller-supplied parts must have been issued
    /// together by a single `wgpu::Instance`.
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

    /// Select the wgpu adapter to drive the engine.
    ///
    /// Accepts wgpu's high-performance hint when it is usable. If native
    /// fallback enumeration is needed, candidates rank discrete > integrated >
    /// virtual > other > CPU. CPU adapters (llvmpipe, lavapipe, SwiftShader,
    /// ...) are rejected by default so a broken GPU driver fails loudly instead
    /// of silently dropping to a software rasterizer in production.
    ///
    /// Opt-in escape hatch: set the environment variable
    /// `ACACIA_ALLOW_CPU_ADAPTER=1` to permit a CPU adapter when no hardware
    /// GPU is present -- e.g. running the GPU/material tests on a headless CI
    /// or Linux box whose only adapter is lavapipe. Even when allowed, a CPU
    /// adapter ranks last (see [`adapter_rank`]), so a real GPU is always
    /// chosen if one exists in the enumerated fallback set. Any value other
    /// than `"1"` (or leaving the variable unset) keeps the default rejection,
    /// so default behaviour is unchanged. Android also retains its longstanding
    /// software-rasterizer fallback without requiring this opt-in.
    async fn select_adapter_async(
        instance: &wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<wgpu::Adapter, GpuError> {
        let allow_cpu = cpu_adapters_allowed();

        let hint_adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface,
                force_fallback_adapter: false,
            })
            .await;

        match hint_adapter {
            Ok(a) if adapter_is_acceptable(a.get_info().device_type, allow_cpu) => Ok(a),
            #[cfg(target_arch = "wasm32")]
            _ => Err(GpuError::NoAdapter),
            #[cfg(not(target_arch = "wasm32"))]
            _ => {
                let mut all: Vec<wgpu::Adapter> =
                    instance.enumerate_adapters(wgpu::Backends::PRIMARY).await;
                // Pick the best acceptable adapter. Real GPUs outrank a CPU
                // adapter, and a CPU adapter is a candidate only when
                // `allow_cpu` is set, so a real GPU always wins when present.
                let device_types: Vec<wgpu::DeviceType> =
                    all.iter().map(|a| a.get_info().device_type).collect();
                if let Some(best) = select_best_adapter_index(&device_types, allow_cpu) {
                    return Ok(all.swap_remove(best));
                }
                // No acceptable adapter exists. On Android the only Vulkan
                // device may be a software rasterizer -- notably the
                // SwiftShader-backed emulator, whose adapter reports as `Cpu`.
                // There a slow rendered frame beats a black screen, and real
                // devices always expose a hardware Vulkan GPU so this path is
                // emulator-only. Every other platform keeps rejecting software
                // fallbacks so a broken GPU driver fails loudly instead of
                // silently dropping to llvmpipe.
                #[cfg(target_os = "android")]
                if let Some(software) = all.into_iter().next() {
                    tracing::warn!(
                        "no hardware GPU adapter found; falling back to software \
                         rendering on '{}'",
                        software.get_info().name
                    );
                    return Ok(software);
                }
                Err(GpuError::NoAdapter)
            }
        }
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
            // Allows writing timestamps directly on the command encoder (between
            // render passes), which the profiler's per-pass GPU timing uses.
            wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
            wgpu::Features::FLOAT32_FILTERABLE,
            wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
            wgpu::Features::TEXTURE_COMPRESSION_BC,
            wgpu::Features::TEXTURE_COMPRESSION_ETC2,
            wgpu::Features::TEXTURE_COMPRESSION_ASTC,
            wgpu::Features::MULTIVIEW,
            wgpu::Features::SHADER_F16,
            wgpu::Features::MULTI_DRAW_INDIRECT_COUNT,
            wgpu::Features::INDIRECT_FIRST_INSTANCE,
            // Bindless texture arrays for GPU-driven multi-material batching: a
            // single draw of N instances samples N distinct albedos from one
            // `binding_array<texture_2d<f32>>` indexed per instance, with no
            // per-draw texture rebind. `TEXTURE_BINDING_ARRAY` enables the array
            // binding; the NON_UNIFORM_INDEXING feature permits the per-fragment
            // (non-uniform) index; `PARTIALLY_BOUND_BINDING_ARRAY` lets the array
            // declare a fixed size with unused trailing slots left unbound. All
            // three are requested only when advertised, so adapters lacking them
            // simply never select the bindless pipeline (the gated draw path).
            wgpu::Features::TEXTURE_BINDING_ARRAY,
            wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
            wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY,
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
        let adapter_max_multiview = adapter_limits.max_multiview_view_count;
        let adapter_max_sampled_textures = adapter_limits.max_sampled_textures_per_shader_stage;
        let adapter_max_binding_array_elements =
            adapter_limits.max_binding_array_elements_per_shader_stage;
        let mut limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits);
        limits.max_bind_groups = limits.max_bind_groups.max(7).min(adapter_max_bind_groups);
        // `downlevel_defaults` leaves the multiview view-count limit at 0, which
        // would reject any multiview pass even when the MULTIVIEW feature is
        // enabled. Raise it to the adapter's advertised maximum so array-target
        // multiview passes (e.g. multiview shadows) are usable.
        limits.max_multiview_view_count = adapter_max_multiview;
        // Bindless texture arrays declare a fixed-size `binding_array` (capacity
        // BINDLESS_TEXTURE_ARRAY_SIZE) in one fragment stage, which counts
        // against `max_sampled_textures_per_shader_stage` (downlevel default 16).
        // Raise it to fit the array when the adapter supports the binding-array
        // feature, clamped to the adapter's own ceiling. Non-bindless adapters
        // keep the default, so nothing changes for them.
        if adapter
            .features()
            .contains(wgpu::Features::TEXTURE_BINDING_ARRAY)
        {
            limits.max_sampled_textures_per_shader_stage = limits
                .max_sampled_textures_per_shader_stage
                .max(BINDLESS_TEXTURE_ARRAY_SIZE)
                .min(adapter_max_sampled_textures);
            limits.max_binding_array_elements_per_shader_stage = limits
                .max_binding_array_elements_per_shader_stage
                .max(BINDLESS_TEXTURE_ARRAY_SIZE)
                .min(adapter_max_binding_array_elements);
        }
        limits
    }
}

/// Whether CPU (software) adapters are permitted, read from the
/// `ACACIA_ALLOW_CPU_ADAPTER` environment variable. Returns `true` only when
/// the value is exactly `"1"`; unset or any other value keeps the default
/// behaviour of rejecting software adapters. This is the single place the
/// variable is read, so the accept check and the ranking below stay in sync.
fn cpu_adapters_allowed() -> bool {
    std::env::var("ACACIA_ALLOW_CPU_ADAPTER").as_deref() == Ok("1")
}

/// Whether an adapter of `device_type` may be used. Non-CPU adapters are always
/// acceptable; a CPU adapter is acceptable only when `allow_cpu` is set.
fn adapter_is_acceptable(device_type: wgpu::DeviceType, allow_cpu: bool) -> bool {
    allow_cpu || device_type != wgpu::DeviceType::Cpu
}

/// Preference rank for an adapter's device type (lower is better). CPU adapters
/// always rank last, so a real GPU is chosen ahead of a software rasterizer
/// even when CPU adapters are permitted.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn adapter_rank(device_type: wgpu::DeviceType) -> u8 {
    match device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// Index of the best acceptable adapter in `device_types`, or `None` when none
/// is acceptable. Candidates are filtered by [`adapter_is_acceptable`] (a CPU
/// adapter qualifies only when `allow_cpu` is set), then ranked by
/// [`adapter_rank`] with the first adapter of the best rank winning ties.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn select_best_adapter_index(device_types: &[wgpu::DeviceType], allow_cpu: bool) -> Option<usize> {
    device_types
        .iter()
        .enumerate()
        .filter(|(_, &device_type)| adapter_is_acceptable(device_type, allow_cpu))
        .min_by_key(|(_, &device_type)| adapter_rank(device_type))
        .map(|(index, _)| index)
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

    #[test]
    fn supports_f16_matches_enabled_feature() {
        let Some(gpu) = try_init_gpu() else { return };
        // `supports_f16()` must reflect whether SHADER_F16 was enabled on the
        // device. The value is adapter-dependent, so only assert consistency.
        assert_eq!(
            gpu.supports_f16(),
            gpu.features().contains(wgpu::Features::SHADER_F16),
        );
    }

    #[test]
    fn supports_multi_draw_indirect_matches_downlevel_capability() {
        let Some(gpu) = try_init_gpu() else { return };
        let downlevel = gpu.adapter().get_downlevel_capabilities();
        assert_eq!(
            gpu.supports_multi_draw_indirect(),
            downlevel
                .flags
                .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION),
        );
    }

    #[test]
    fn supports_cube_array_shadows_matches_downlevel_flags() {
        let Some(gpu) = try_init_gpu() else { return };
        let downlevel = gpu.adapter().get_downlevel_capabilities();
        assert_eq!(
            gpu.supports_cube_array_shadows(),
            downlevel
                .flags
                .contains(wgpu::DownlevelFlags::CUBE_ARRAY_TEXTURES)
                && downlevel
                    .flags
                    .contains(wgpu::DownlevelFlags::COMPARISON_SAMPLERS),
        );
    }

    #[test]
    fn supports_multi_draw_indirect_count_matches_enabled_feature() {
        let Some(gpu) = try_init_gpu() else { return };
        assert_eq!(
            gpu.supports_multi_draw_indirect_count(),
            gpu.features()
                .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT),
        );
    }

    #[test]
    fn terrain_texture_features_are_requested_when_available() {
        let Some(gpu) = try_init_gpu() else { return };
        let supported = gpu.adapter().features();
        for feature in [
            wgpu::Features::FLOAT32_FILTERABLE,
            wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
        ] {
            if supported.contains(feature) {
                assert!(
                    gpu.features().contains(feature),
                    "GpuDevice must request terrain texture feature {feature:?} when supported",
                );
            }
        }
    }

    use super::{adapter_is_acceptable, adapter_rank, select_best_adapter_index};
    use wgpu::DeviceType;

    const HARDWARE_TYPES: [DeviceType; 4] = [
        DeviceType::DiscreteGpu,
        DeviceType::IntegratedGpu,
        DeviceType::VirtualGpu,
        DeviceType::Other,
    ];

    #[test]
    fn cpu_adapter_rejected_by_default() {
        assert!(!adapter_is_acceptable(DeviceType::Cpu, false));
    }

    #[test]
    fn cpu_adapter_accepted_when_allowed() {
        assert!(adapter_is_acceptable(DeviceType::Cpu, true));
    }

    #[test]
    fn hardware_adapters_always_acceptable() {
        for device_type in HARDWARE_TYPES {
            assert!(adapter_is_acceptable(device_type, false));
            assert!(adapter_is_acceptable(device_type, true));
        }
    }

    #[test]
    fn cpu_ranks_last() {
        let cpu = adapter_rank(DeviceType::Cpu);
        for device_type in HARDWARE_TYPES {
            assert!(
                adapter_rank(device_type) < cpu,
                "{device_type:?} must rank ahead of Cpu",
            );
        }
        // Full preference order: discrete < integrated < virtual < other < cpu.
        assert!(adapter_rank(DeviceType::DiscreteGpu) < adapter_rank(DeviceType::IntegratedGpu));
        assert!(adapter_rank(DeviceType::IntegratedGpu) < adapter_rank(DeviceType::VirtualGpu));
        assert!(adapter_rank(DeviceType::VirtualGpu) < adapter_rank(DeviceType::Other));
    }

    #[test]
    fn selects_gpu_over_cpu_when_allowed() {
        // A real GPU must always win, even with CPU adapters permitted.
        let types = [DeviceType::Cpu, DeviceType::DiscreteGpu];
        assert_eq!(select_best_adapter_index(&types, true), Some(1));
    }

    #[test]
    fn selects_discrete_over_integrated() {
        let types = [DeviceType::IntegratedGpu, DeviceType::DiscreteGpu];
        assert_eq!(select_best_adapter_index(&types, false), Some(1));
        assert_eq!(select_best_adapter_index(&types, true), Some(1));
    }

    #[test]
    fn rejects_cpu_only_by_default() {
        let types = [DeviceType::Cpu];
        assert_eq!(select_best_adapter_index(&types, false), None);
    }

    #[test]
    fn selects_cpu_only_when_allowed() {
        let types = [DeviceType::Cpu];
        assert_eq!(select_best_adapter_index(&types, true), Some(0));
    }

    #[test]
    fn first_adapter_of_equal_rank_selected() {
        let types = [DeviceType::IntegratedGpu, DeviceType::IntegratedGpu];
        assert_eq!(select_best_adapter_index(&types, false), Some(0));
    }
}
