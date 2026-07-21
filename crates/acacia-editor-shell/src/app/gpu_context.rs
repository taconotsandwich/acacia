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
            Self::initialize_gpu()
        }

        #[cfg(not(feature = "editor-package-acacia-render"))]
        {
            Ok(None)
        }
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn initialize_gpu() -> Result<Option<Self>, slint::PlatformError> {
        slint::BackendSelector::new().select()?;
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
        Ok(Some(Self { gpu }))
    }

    #[cfg(feature = "editor-package-acacia-render")]
    pub(super) fn gpu(&self) -> &GpuDevice {
        &self.gpu
    }

    #[cfg(feature = "editor-package-acacia-render")]
    pub(super) fn exercise_close_probe(&self) {
        let _ = self.gpu.poll();
    }
}
