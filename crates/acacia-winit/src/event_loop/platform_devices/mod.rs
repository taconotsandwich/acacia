//! Platform-specific pen and motion sensor bridges.

#[cfg(target_os = "android")]
pub(super) mod android_sensors;
#[cfg(target_os = "ios")]
pub(super) mod ios_pen;
#[cfg(target_os = "ios")]
pub(super) mod ios_sensors;
#[cfg(target_arch = "wasm32")]
pub(super) mod web_sensors;
#[cfg(target_os = "windows")]
pub(super) mod windows_pen;
