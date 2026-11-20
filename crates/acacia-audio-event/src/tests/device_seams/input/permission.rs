#[cfg(all(not(test), target_os = "android"))]
pub use acacia_audio_device::set_android_activity;
