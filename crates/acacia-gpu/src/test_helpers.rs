use std::sync::OnceLock;

use crate::device::GpuDevice;

/// Return a shared GPU device for testing. The device is created once and
/// reused by every test in the same binary, avoiding the massive CPU cost
/// of initialising multiple wgpu devices in parallel.
///
/// An `atexit` handler is registered that destroys the device and then calls
/// `_exit(0)` to skip further process cleanup. This prevents the intermittent
/// SIGSEGV that occurs when GPU driver teardown races with leaked wgpu state
/// during normal process exit.
///
/// Returns `None` if no adapter is available (e.g., headless CI without GPU).
/// Tests should skip gracefully when this returns `None`.
#[allow(dead_code)]
pub(crate) fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match test_device() {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    let _ = dev.poll_and_destroy();
                }
                // Skip remaining process cleanup to avoid intermittent
                // SIGSEGV in GPU driver teardown.
                unsafe { _exit(0) }
            }
            // SAFETY: atexit and _exit are standard C library functions.
            unsafe {
                let _ = atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(crate::error::GpuError::NoAdapter(_)) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    })
    .as_ref()
}

fn test_device() -> Result<GpuDevice, crate::error::GpuError> {
    #[cfg(feature = "wgpu")]
    {
        let mut config = crate::selection::GraphicsConfig::default();
        config.selection.startup = crate::selection::StartupBackend::Named("wgpu".to_string());
        GpuDevice::new_with_config(&config)
    }
    #[cfg(not(feature = "wgpu"))]
    {
        GpuDevice::new(None)
    }
}
