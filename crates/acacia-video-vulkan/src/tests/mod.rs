use std::sync::OnceLock;

use acacia_gpu::GpuDevice;

mod av1;
mod backend;
mod conformance;
mod probe;
mod session;

static DEVICE: OnceLock<GpuDevice> = OnceLock::new();

/// The renderer GPU every Vulkan test shares.
///
/// One device for the whole test binary, because the backend borrows the
/// renderer's logical device rather than opening its own: a second device here
/// would be judging hardware the engine never talks to.
fn device() -> &'static GpuDevice {
    DEVICE.get_or_init(|| GpuDevice::new(None).expect("the test machine opens its renderer GPU"))
}
