//! The wgpu implementation of [`GpuBackend`] — today's sole backend. All
//! wgpu-specific boot policy lives here: instance flags, adapter ranking and
//! CPU-adapter gating, the feature/limit request set, and surface format
//! selection.

use super::{GpuBackend, SurfaceParams};
use crate::device::BINDLESS_TEXTURE_ARRAY_SIZE;
use crate::error::GpuError;

/// wgpu-backed [`GpuBackend`] implementation.
pub struct WgpuBackend;

#[derive(Debug, thiserror::Error)]
pub enum WgpuSurfaceAcquireError {
    #[error("surface frame acquisition timed out")]
    Timeout,
    #[error("surface is occluded")]
    Occluded,
    #[error("surface configuration is outdated")]
    Outdated,
    #[error("surface was lost")]
    Lost,
    #[error("surface frame acquisition failed validation")]
    Validation,
}

impl GpuBackend for WgpuBackend {
    type Instance = wgpu::Instance;
    type Adapter = wgpu::Adapter;
    type Device = wgpu::Device;
    type Queue = wgpu::Queue;
    type SurfaceTarget<'window> = wgpu::SurfaceTarget<'window>;
    type Surface<'window> = wgpu::Surface<'window>;
    type Frame = wgpu::SurfaceTexture;
    type AcquireError = WgpuSurfaceAcquireError;

    fn create_instance() -> wgpu::Instance {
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

        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        descriptor.flags = flags;
        wgpu::Instance::new(descriptor)
    }

    /// Select the wgpu adapter to drive the engine.
    ///
    /// Native targets request a high-performance adapter. Browser targets omit
    /// the hint and let the browser/OS choose; Chromium ignores it on Windows
    /// and emits a warning when it is supplied. If native fallback enumeration
    /// is needed, candidates rank discrete > integrated > virtual > other > CPU.
    /// CPU adapters (llvmpipe, lavapipe, SwiftShader, ...) are rejected by
    /// default so a broken GPU driver fails loudly instead of silently dropping
    /// to a software rasterizer in production.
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
    async fn select_adapter(
        instance: &Self::Instance,
        compatible_surface: Option<&Self::Surface<'_>>,
    ) -> Result<Self::Adapter, GpuError> {
        let allow_cpu = cpu_adapters_allowed();

        let hint_adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: initial_adapter_power_preference(cfg!(target_arch = "wasm32")),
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

    async fn request_device(
        adapter: &wgpu::Adapter,
    ) -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
        let info = adapter.get_info();
        tracing::info!(
            "GPU adapter: {} ({:?}, {:?})",
            info.name,
            info.device_type,
            info.backend,
        );

        let requested_features = required_features() | optional_features(adapter);

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("acacia"),
                required_features: requested_features,
                required_limits: required_limits(adapter),
                ..Default::default()
            })
            .await?;

        Ok((device, queue))
    }

    fn create_surface<'window>(
        instance: &Self::Instance,
        target: Self::SurfaceTarget<'window>,
    ) -> Result<Self::Surface<'window>, GpuError> {
        Ok(instance.create_surface(target)?)
    }

    fn configure_surface(
        surface: &Self::Surface<'_>,
        adapter: &Self::Adapter,
        device: &Self::Device,
        params: &SurfaceParams,
    ) -> Result<wgpu::TextureFormat, GpuError> {
        let caps = surface.get_capabilities(adapter);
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

        let present_mode = if params.vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | params.extra_usage,
            format,
            width: params.width,
            height: params.height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };

        surface.configure(device, &config);

        Ok(format)
    }

    fn acquire_frame(surface: &Self::Surface<'_>) -> Result<Self::Frame, Self::AcquireError> {
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Ok(frame),
            wgpu::CurrentSurfaceTexture::Timeout => Err(WgpuSurfaceAcquireError::Timeout),
            wgpu::CurrentSurfaceTexture::Occluded => Err(WgpuSurfaceAcquireError::Occluded),
            wgpu::CurrentSurfaceTexture::Outdated => Err(WgpuSurfaceAcquireError::Outdated),
            wgpu::CurrentSurfaceTexture::Lost => Err(WgpuSurfaceAcquireError::Lost),
            wgpu::CurrentSurfaceTexture::Validation => Err(WgpuSurfaceAcquireError::Validation),
        }
    }

    fn present_frame(frame: Self::Frame) {
        frame.present();
    }
}

fn is_supported_frame_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Bgra8Unorm
    )
}

fn initial_adapter_power_preference(is_browser: bool) -> wgpu::PowerPreference {
    if is_browser {
        wgpu::PowerPreference::None
    } else {
        wgpu::PowerPreference::HighPerformance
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

#[cfg(test)]
mod tests;
