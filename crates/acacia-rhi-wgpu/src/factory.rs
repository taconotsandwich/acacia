use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    future::Future,
    pin::pin,
    sync::OnceLock,
    task::{Context, Waker},
};

use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture, RhiResult,
    SharedSurfaceTarget,
};
use parking_lot::Mutex;

use crate::{
    capabilities::{adapter_info, requested_limits, required_format_features, wgpu_features},
    device::WgpuDevice,
    surface::create_surface,
};

pub struct WgpuBackendFactory {
    #[cfg(target_arch = "wasm32")]
    data: send_wrapper::SendWrapper<FactoryData>,
    #[cfg(not(target_arch = "wasm32"))]
    data: FactoryData,
}

struct FactoryData {
    instance: wgpu::Instance,
    last_enumeration: Mutex<Option<CachedAdapters>>,
}

struct CachedAdapters {
    surface_key: Option<usize>,
    adapters: Vec<(wgpu::Adapter, bool)>,
}

impl WgpuBackendFactory {
    #[must_use]
    pub fn new() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let data = FactoryData {
            instance: shared_instance(),
            last_enumeration: Mutex::new(None),
        };
        #[cfg(target_arch = "wasm32")]
        let data = send_wrapper::SendWrapper::new(FactoryData {
            instance: wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::PRIMARY,
                flags: instance_flags(),
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            }),
            last_enumeration: Mutex::new(None),
        });
        Self { data }
    }

    async fn matching_adapters(&self, target: Option<SharedSurfaceTarget>) -> RhiResult<Vec<(wgpu::Adapter, bool)>> {
        let surface = target
            .map(|target| create_surface(&self.data.instance, target))
            .transpose()?;
        let mut matching = Vec::new();
        for adapter in self.data.instance.enumerate_adapters(wgpu::Backends::PRIMARY).await {
            let can_present = surface
                .as_ref()
                .is_some_and(|surface| adapter.is_surface_supported(surface));
            if surface.is_none() || can_present {
                matching.push((adapter, can_present));
            }
        }
        Ok(matching)
    }
}

impl Default for WgpuBackendFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl RhiBackendFactory for WgpuBackendFactory {
    fn backend_id(&self) -> BackendId {
        BackendId::WGPU
    }

    fn enumerate_adapters(
        &self,
        compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async move {
            let surface_key = compatible_surface.as_ref().map(surface_key);
            let adapters = self.matching_adapters(compatible_surface).await?;
            let result = adapters
                .iter()
                .enumerate()
                .map(|(index, (adapter, can_present))| {
                    Ok(adapter_info(
                        adapter,
                        u32::try_from(index).map_err(|_| RhiError::ResourceExhausted {
                            reason: "wgpu exposed more than u32::MAX adapters".into(),
                        })?,
                        *can_present,
                        None,
                    ))
                })
                .collect();
            *self.data.last_enumeration.lock() = Some(CachedAdapters { surface_key, adapters });
            result
        })
    }

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async move {
            let surface_key = request.compatible_surface.as_ref().map(surface_key);
            let cached = self
                .data
                .last_enumeration
                .lock()
                .as_ref()
                .filter(|cached| cached.surface_key == surface_key)
                .map(|cached| cached.adapters.clone());
            let adapters = match cached {
                Some(adapters) => adapters,
                None => self.matching_adapters(request.compatible_surface).await?,
            };
            let index = request.adapter_index as usize;
            let (adapter, can_present) = adapters.into_iter().nth(index).ok_or(RhiError::AdapterNotFound {
                backend: BackendId::WGPU,
                adapter_index: request.adapter_index,
            })?;
            let supported_info = adapter_info(&adapter, request.adapter_index, can_present, None);
            let requirements = request
                .device
                .requirements
                .normalized_for_device_request(request.device.optional_features, &supported_info.capabilities);
            requirements.validate_against(&supported_info.capabilities)?;
            let features = wgpu_features(requirements.features);
            let features = required_format_features(&requirements.formats, &adapter, features)?;
            #[cfg(not(target_arch = "wasm32"))]
            let features = if adapter.get_info().backend == wgpu::Backend::Vulkan {
                features | (adapter.features() & wgpu::Features::PIPELINE_CACHE)
            } else {
                features
            };
            let limits = requested_limits(&adapter.limits(), features);
            let descriptor = wgpu::DeviceDescriptor {
                label: request.device.label.as_deref(),
                required_features: features,
                required_limits: limits,
                ..Default::default()
            };
            let (device, queue) =
                adapter
                    .request_device(&descriptor)
                    .await
                    .map_err(|error| RhiError::DeviceRequestRejected {
                        backend: BackendId::WGPU,
                        reason: error.to_string(),
                    })?;
            let enabled = (device.features(), device.limits());
            let mut info = adapter_info(&adapter, request.adapter_index, can_present, Some(enabled));
            info.capabilities.timestamp_period_picoseconds =
                acacia_rhi::Fact::estimated((f64::from(queue.get_timestamp_period()) * 1_000.0).round() as u64);
            let device = Arc::new(WgpuDevice::new(
                self.data.instance.clone(),
                adapter,
                device,
                queue,
                info.clone(),
            ));
            Ok(OpenedDevice { adapter: info, device })
        })
    }
}

fn base_instance_flags() -> wgpu::InstanceFlags {
    // Vulkan loader 1.4.341.0's `loader_get_icd_and_device` walks the global
    // instance, ICD, and logical-device lists under
    // `loader_global_instance_list_lock` alone while `vkCreateInstance`,
    // `vkEnumeratePhysicalDevices`, `vkCreateDevice`, and `vkDestroyDevice`
    // mutate and free them under `loader_lock` alone. `wgpu-hal` enables
    // `VK_EXT_debug_utils` and calls `vkSetDebugUtilsObjectNameEXT` (which
    // enters that path on object creation and pass encoding) only when
    // `InstanceFlags::DEBUG` is set.
    //
    // Omitting `DEBUG` by default loses driver-side Vulkan object names and
    // Vulkan validation-layer messages delivered through the debug-utils
    // messenger, because both require `VK_EXT_debug_utils`. `wgpu`'s own
    // validation and resource labels in `wgpu` error messages stay active;
    // single-device captures can opt back in by setting `WGPU_DEBUG=1`.
    #[cfg(target_os = "android")]
    {
        wgpu::InstanceFlags::empty()
    }
    #[cfg(not(target_os = "android"))]
    {
        wgpu::InstanceFlags::default().difference(wgpu::InstanceFlags::DEBUG)
    }
}

#[cfg(target_arch = "wasm32")]
fn instance_flags() -> wgpu::InstanceFlags {
    base_instance_flags()
}

#[cfg(not(target_arch = "wasm32"))]
fn instance_flags() -> wgpu::InstanceFlags {
    let mut flags = base_instance_flags();
    // Workspace `wgpu` disables default features, so `wgpu-types/std` is off
    // and `InstanceFlags::with_env` cannot read the process environment; read
    // `WGPU_DEBUG` directly with the same "0" vs set semantics.
    if let Some(value) = std::env::var_os("WGPU_DEBUG") {
        flags.set(wgpu::InstanceFlags::DEBUG, value != "0");
    }
    flags
}

/// Returns the process-wide native `wgpu::Instance` configured with Acacia's
/// default instance flags and pre-enumerated once before first use.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn shared_instance() -> wgpu::Instance {
    static SHARED_INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
    SHARED_INSTANCE
        .get_or_init(|| {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::PRIMARY,
                flags: instance_flags(),
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            });
            // Enumerate adapters once inside initialization so the Vulkan loader
            // unloads drivers with no physical device before any caller opens a
            // logical device. Returned adapters are discarded so later
            // enumerations still observe changes in available GPUs.
            let mut enumeration = pin!(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
            let mut context = Context::from_waker(Waker::noop());
            let _ = enumeration.as_mut().poll(&mut context);
            instance
        })
        .clone()
}

fn surface_key(target: &SharedSurfaceTarget) -> usize {
    target.get() as *const dyn acacia_rhi::WindowSurfaceTarget as *const () as usize
}

#[cfg(test)]
#[path = "tests/factory/mod.rs"]
mod tests;
