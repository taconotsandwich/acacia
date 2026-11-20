use std::sync::Arc;

use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture,
    RhiResult, SharedSurfaceTarget,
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
        #[cfg(target_os = "android")]
        let flags = wgpu::InstanceFlags::empty();
        #[cfg(not(target_os = "android"))]
        let flags = wgpu::InstanceFlags::default();
        let data = FactoryData {
            instance: wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::PRIMARY,
                flags,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            }),
            last_enumeration: Mutex::new(None),
        };
        #[cfg(target_arch = "wasm32")]
        let data = send_wrapper::SendWrapper::new(data);
        Self { data }
    }

    async fn matching_adapters(
        &self,
        target: Option<SharedSurfaceTarget>,
    ) -> RhiResult<Vec<(wgpu::Adapter, bool)>> {
        let surface = target
            .map(|target| create_surface(&self.data.instance, target))
            .transpose()?;
        let mut matching = Vec::new();
        for adapter in self
            .data
            .instance
            .enumerate_adapters(wgpu::Backends::PRIMARY)
            .await
        {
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
            *self.data.last_enumeration.lock() = Some(CachedAdapters {
                surface_key,
                adapters,
            });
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
            let (adapter, can_present) =
                adapters
                    .into_iter()
                    .nth(index)
                    .ok_or(RhiError::AdapterNotFound {
                        backend: BackendId::WGPU,
                        adapter_index: request.adapter_index,
                    })?;
            let supported_info = adapter_info(&adapter, request.adapter_index, can_present, None);
            let requirements = request.device.requirements.normalized_for_device_request(
                request.device.optional_features,
                &supported_info.capabilities,
            );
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
            let (device, queue) = adapter.request_device(&descriptor).await.map_err(|error| {
                RhiError::DeviceRequestRejected {
                    backend: BackendId::WGPU,
                    reason: error.to_string(),
                }
            })?;
            let enabled = (device.features(), device.limits());
            let mut info =
                adapter_info(&adapter, request.adapter_index, can_present, Some(enabled));
            info.capabilities.timestamp_period_picoseconds = acacia_rhi::Fact::estimated(
                (f64::from(queue.get_timestamp_period()) * 1_000.0).round() as u64,
            );
            let device = Arc::new(WgpuDevice::new(
                self.data.instance.clone(),
                adapter,
                device,
                queue,
                info.clone(),
            ));
            Ok(OpenedDevice {
                adapter: info,
                device,
            })
        })
    }
}

fn surface_key(target: &SharedSurfaceTarget) -> usize {
    target.get() as *const dyn acacia_rhi::WindowSurfaceTarget as *const () as usize
}
