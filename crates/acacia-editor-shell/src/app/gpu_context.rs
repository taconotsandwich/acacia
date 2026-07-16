#[cfg(feature = "editor-package-acacia-render")]
use acacia_gpu::GpuDevice;

pub(super) struct EditorGpuContext {
    #[cfg(feature = "editor-package-acacia-render")]
    gpu: GpuDevice,
}

impl EditorGpuContext {
    pub(super) fn initialize() -> Result<Option<Self>, slint::PlatformError> {
        #[cfg(feature = "editor-package-acacia-render")]
        {
            Self::initialize_wgpu()
        }

        #[cfg(not(feature = "editor-package-acacia-render"))]
        {
            Ok(None)
        }
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn initialize_wgpu() -> Result<Option<Self>, slint::PlatformError> {
        let gpu = match GpuDevice::new(None) {
            Ok(gpu) => gpu,
            Err(err) => {
                tracing::warn!(
                    target: "viewport",
                    "shared editor GPU unavailable; viewport rendering is disabled: {err}"
                );
                return Ok(None);
            }
        };
        slint::BackendSelector::new()
            .require_wgpu_28(slint::wgpu_28::WGPUConfiguration::Manual {
                instance: gpu.instance().clone(),
                adapter: gpu.adapter().clone(),
                device: gpu.device().clone(),
                queue: gpu.queue().clone(),
            })
            .select()?;
        Ok(Some(Self { gpu }))
    }

    #[cfg(feature = "editor-package-acacia-render")]
    pub(super) fn gpu(&self) -> &GpuDevice {
        &self.gpu
    }
}
