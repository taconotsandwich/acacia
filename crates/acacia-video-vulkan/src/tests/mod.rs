use std::sync::OnceLock;

use acacia_core::GraphicsBackendPreference;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::{
    GpuRequirement, REQUIRE_GPU_ENV, gpu_requirement, gpu_test_graphics_config, validate_gpu_test_adapter,
};

mod av1;
mod backend;
mod conformance;
mod probe;
mod session;

static DEVICE: OnceLock<Option<GpuDevice>> = OnceLock::new();

/// The renderer GPU every Vulkan test shares, on the native Vulkan backend.
///
/// One device for the whole test binary, because the backend borrows the
/// renderer's logical device rather than opening its own: a second device here
/// would be judging hardware the engine never talks to. The test environment
/// picks the adapter; without a device the caller skips, unless
/// `ACACIA_REQUIRE_GPU=1` promises one.
pub(crate) fn gpu_or_skip() -> Option<&'static GpuDevice> {
    DEVICE
        .get_or_init(|| {
            let mut config = gpu_test_graphics_config();
            config.backend = GraphicsBackendPreference::Native;
            match GpuDevice::new_with_config(&config).and_then(validate_gpu_test_adapter) {
                Ok(device) => Some(device),
                Err(error) => {
                    assert!(
                        gpu_requirement() != GpuRequirement::Required,
                        "{REQUIRE_GPU_ENV}=1 requires a native Vulkan device: {error}"
                    );
                    eprintln!("skip: no native Vulkan device: {error}");
                    None
                }
            }
        })
        .as_ref()
}
