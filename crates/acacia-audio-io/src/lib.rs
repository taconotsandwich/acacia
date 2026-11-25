//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.
//!
//! The platform side of audio: output streams, microphone capture, device
//! lists and the platform audio session.

#![cfg_attr(
    all(
        target_arch = "wasm32",
        feature = "web-worklet",
        target_feature = "atomics"
    ),
    feature(stdarch_wasm_atomic_wait)
)]

#[cfg(feature = "test-support")]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
 ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

#[cfg(all(target_os = "android", not(test)))]
pub mod android;
#[cfg(target_os = "ios")]
pub mod apple_io;
pub mod device_config;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
pub mod device_pcm;
pub mod devices;
pub mod input;
pub mod output;
pub mod runtime_control;
pub mod session;

pub use devices::{
    AudioDefaultDeviceChange, AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange,
    AudioDeviceUpdate, AudioDevices,
};
#[cfg(all(not(test), target_os = "android"))]
pub use input::set_android_activity;
pub use input::{
    AudioInput, AudioInputInspection, AudioInputMonitorOptions, AudioInputSession,
    AudioInputSessionId, AudioInputSessionInspection,
};
pub use output::{
    AUDIO_OUTPUT_PROBE_SAMPLE_RATE, AudioOutputFormat, AudioOutputStream, audio_has_error,
    probe_default_audio_output_device,
};
pub use session::{AudioSessionChange, AudioSessionReason, AudioSessionRecovery};

/// The target rustflags an AudioWorklet build for the Web adds: atomics and
/// one imported, shared memory that the page and the worklet both use.
pub const WEB_WORKLET_RUSTFLAG: &str = "-C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base";

#[cfg(feature = "test-support")]
pub mod testing {

    /// Apply the production audio render worker's policy to this test thread.
    #[cfg(target_os = "macos")]
    pub fn configure_render_thread() -> Result<(), i32> {
        crate::output::configure_render_thread()
    }
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(any(test, feature = "test-support"))]
pub mod workloads;
