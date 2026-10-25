use std::sync::Arc;

use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture,
    RhiResult, SharedSurfaceTarget,
};
use objc2_metal::{MTLCopyAllDevices, MTLDevice};

use super::{capabilities::adapter_info, device::MetalDevice};

#[derive(Debug, Default, Clone, Copy)]
pub struct MetalBackendFactory;

impl MetalBackendFactory {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl RhiBackendFactory for MetalBackendFactory {
    fn backend_id(&self) -> BackendId {
        BackendId::METAL
    }

    fn enumerate_adapters(
        &self,
        _compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async {
            let devices = MTLCopyAllDevices();
            Ok(devices
                .iter()
                .enumerate()
                .map(|(index, device)| adapter_info(index as u32, &device))
                .collect())
        })
    }

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async move {
            let devices = MTLCopyAllDevices();
            let device = devices.iter().nth(request.adapter_index as usize).ok_or(
                RhiError::AdapterNotFound {
                    backend: BackendId::METAL,
                    adapter_index: request.adapter_index,
                },
            )?;
            let info = adapter_info(request.adapter_index, &device);
            let requirements = request.device.requirements.normalized_for_device_request(
                request.device.optional_features,
                &info.capabilities,
            );
            requirements.validate_against(&info.capabilities)?;
            let queue =
                device
                    .newCommandQueue()
                    .ok_or_else(|| RhiError::DeviceRequestRejected {
                        backend: BackendId::METAL,
                        reason: "Metal did not create a command queue".to_string(),
                    })?;
            let device = Arc::new(MetalDevice::new(device, queue, info));
            let info = device.info.clone();
            let requirements = request.device.requirements.normalized_for_device_request(
                request.device.optional_features,
                &info.capabilities,
            );
            requirements.validate_against(&info.capabilities)?;
            Ok(OpenedDevice {
                adapter: info,
                device,
            })
        })
    }
}
