use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture,
    RhiResult, SharedSurfaceTarget,
};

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
            Err(RhiError::Unsupported {
                operation: "Metal is available only on macOS",
            })
        })
    }

    fn open_device(&self, _request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async {
            Err(RhiError::Unsupported {
                operation: "Metal is available only on macOS",
            })
        })
    }
}
