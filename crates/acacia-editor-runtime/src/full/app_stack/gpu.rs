use acacia_gpu::{GpuDevice, GpuError, GraphicsConfig};

// The offscreen device runs the target's native backend, the one its shader
// library is baked for.
fn open(config: &GraphicsConfig) -> Result<GpuDevice, GpuError> {
    let device = GpuDevice::new_with_config(config)?;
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
