//! AV1 hardware decoding through VideoToolbox on Apple platforms.

use std::sync::Arc;

use acacia_video::DecodeBackend;

#[cfg(all(
    target_vendor = "apple",
    target_arch = "aarch64",
    not(any(target_os = "watchos", target_os = "tvos"))
))]
mod decoder;
#[cfg(all(
    target_vendor = "apple",
    target_arch = "aarch64",
    not(any(target_os = "watchos", target_os = "tvos"))
))]
mod ffi;
#[cfg(any(
    all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    ),
    test
))]
mod hardware;

/// Build the VideoToolbox backend when the target's deployment floor includes
/// every imported framework entry point.
///
/// Acacia's arm64 macOS, iOS, and visionOS targets meet that floor. Intel
/// macOS, tvOS, watchOS, and non-Apple targets return `None` rather than leave
/// a strong framework import that can fail while the process is loading.
///
/// [`DecodeOptions::threads`](acacia_video::DecodeOptions::threads) does not
/// apply to this backend. VideoToolbox schedules one hardware decode engine;
/// it does not expose a software thread pool for a caller to size.
pub fn backend(gpu: Option<&acacia_gpu::GpuDevice>) -> Option<Arc<dyn DecodeBackend>> {
    #[cfg(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    ))]
    {
        Some(Arc::new(hardware::VideoToolboxBackend(gpu.cloned())))
    }
    #[cfg(not(all(
        target_vendor = "apple",
        target_arch = "aarch64",
        not(any(target_os = "watchos", target_os = "tvos"))
    )))]
    {
        let _ = gpu;
        None
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
