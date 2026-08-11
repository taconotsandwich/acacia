use std::sync::{Arc, OnceLock};

use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture,
    RhiResult, SharedSurfaceTarget,
};

use super::{
    device::VulkanDevice,
    instance::{VulkanError, VulkanInstance},
};

pub struct AshBackendFactory {
    instance: OnceLock<Result<Arc<VulkanInstance>, VulkanError>>,
}

impl AshBackendFactory {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            instance: OnceLock::new(),
        }
    }

    fn instance(&self) -> RhiResult<Arc<VulkanInstance>> {
        match self
            .instance
            .get_or_init(|| VulkanInstance::new().map(Arc::new))
        {
            Ok(instance) => Ok(Arc::clone(instance)),
            Err(error) => Err(error.to_rhi_error()),
        }
    }
}

impl Default for AshBackendFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl RhiBackendFactory for AshBackendFactory {
    fn backend_id(&self) -> BackendId {
        BackendId::VULKAN
    }

    fn enumerate_adapters(
        &self,
        _compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async move {
            // Presentation filtering requires a Vulkan surface and is supplied by the
            // presentation implementation that owns those surface queries.
            self.instance()?
                .enumerate_adapters()
                .map_err(|error| error.to_rhi_error())
        })
    }

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async move {
            let instance = self.instance()?;
            let (physical_device, info) = instance
                .advertised_adapter(request.adapter_index)
                .map_err(|error| error.to_rhi_error())?
                .ok_or(RhiError::AdapterNotFound {
                    backend: BackendId::VULKAN,
                    adapter_index: request.adapter_index,
                })?;
            let requirements = request.device.requirements.normalized_for_device_request(
                request.device.optional_features,
                &info.capabilities,
            );
            requirements.validate_against(&info.capabilities)?;
            let device = VulkanDevice::new(
                instance,
                physical_device,
                info.clone(),
                requirements.features,
            )
            .map_err(|error| error.to_rhi_error())?;

            Ok(OpenedDevice {
                adapter: info,
                device: Arc::new(device),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{BackendId, RhiBackendFactory};

    use super::AshBackendFactory;

    #[test]
    fn factory_identity_does_not_require_a_vulkan_loader() {
        assert_eq!(AshBackendFactory::new().backend_id(), BackendId::VULKAN);
    }
}
