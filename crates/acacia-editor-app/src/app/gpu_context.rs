#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_gpu::GpuDevice;

pub(super) struct EditorGpuContext {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    gpu: GpuDevice,
}

impl EditorGpuContext {
    pub(super) fn initialize() -> Result<Option<Self>, slint::PlatformError> {
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        {
            Self::initialize_gpu()
        }

        #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
        {
            Ok(None)
        }
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    fn initialize_gpu() -> Result<Option<Self>, slint::PlatformError> {
        slint::BackendSelector::new().select()?;
        let gpu = crate::viewport_world::app::create_editor_gpu().map_err(|error| {
            slint::PlatformError::from(format!("failed to initialize the editor GPU: {error}"))
        })?;
        Ok(Some(Self { gpu }))
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(super) fn gpu(&self) -> &GpuDevice {
        &self.gpu
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(super) fn exercise_close_probe(&self) {
        let _ = self.gpu.poll();
    }
}
