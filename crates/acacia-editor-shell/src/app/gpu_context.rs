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
        // Slint retains this queue in its thread-local platform context. Prime
        // wgpu's lock-tracing thread local before Slint installs that context so
        // the context (and its final queue clone) is destroyed first at normal
        // process exit. Otherwise the reverse destructor order makes Queue::drop
        // access an already-destroyed wgpu thread local and abort the process.
        let _ = gpu.queue().submit(std::iter::empty());
        slint::BackendSelector::new()
            .require_wgpu_29(slint::wgpu_29::WGPUConfiguration::Manual {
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

    #[cfg(feature = "editor-package-acacia-render")]
    pub(super) fn exercise_close_probe(&self) {
        // This happens after Slint installs its context. It makes the normal-close
        // regression deterministic: removing the startup prime above would again
        // register wgpu's tracing TLS too late and make the subprocess abort.
        let _ = self.gpu.queue().submit(std::iter::empty());
    }
}
