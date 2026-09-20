use acacia_gpu::{GpuDevice, GpuError, GraphicsConfig};

// The offscreen shader library is baked for wgpu, including on native Metal hosts.
fn open(config: &GraphicsConfig) -> Result<GpuDevice, GpuError> {
    let device = GpuDevice::new_with_backend_factory(
        None,
        config,
        "wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )?;
    acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software)
}

pub(in crate::full) fn create_offscreen_gpu(
    config: &GraphicsConfig,
) -> Result<GpuDevice, GpuError> {
    #[cfg(test)]
    return shared::get(config);
    #[cfg(not(test))]
    open(config)
}

// Serialize test device creation and retain each configuration until exit. The
// Vulkan loader faults when many libtest threads open and close devices at once.
#[cfg(test)]
#[path = "../../tests/full/app_stack/gpu/shared/mod.rs"]
mod shared;
