//! Microphone permission.
//!
//! Android, iOS, macOS 14 and later, and the browser let the user decide
//! whether an app may open the microphone. [`AudioInput::permission`]
//! reports where that stands, [`AudioInput::request_permission`] asks, and the
//! answer arrives as `AudioNotice::InputPermission` once the platform has it.
//! Linux and Windows have no such gate and always report `Granted`.
//!
//! Each platform module exposes one `Permission` type with `poll`, which
//! reads the state the platform holds, and `request`, which asks the user.
//!
//! [`AudioInput::permission`]: super::AudioInput::permission
//! [`AudioInput::request_permission`]: super::AudioInput::request_permission

use std::fmt;

#[cfg(any(target_os = "android", test))]
pub(super) mod android;
#[cfg(all(not(test), target_os = "android"))]
pub use android::set_android_activity;
#[cfg(all(not(test), any(target_os = "ios", target_os = "macos")))]
mod apple;
#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/input/permission/fake.rs"]
pub(super) mod fake;
#[cfg(any(test, target_os = "android", target_os = "ios", target_os = "macos"))]
mod watch;
#[cfg(all(not(test), target_arch = "wasm32"))]
mod web;

#[cfg(all(not(test), target_os = "android"))]
pub(super) use android::Permission;
#[cfg(all(not(test), any(target_os = "ios", target_os = "macos")))]
pub(super) use apple::Permission;
#[cfg(test)]
pub(super) use fake::Permission;
#[cfg(all(not(test), target_arch = "wasm32"))]
pub(super) use web::Permission;

/// Whether the app may open the microphone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioInputPermission {
    /// Nobody has asked the user yet; `AudioInput::request_permission` does.
    #[default]
    Undetermined,
    /// The system is asking; the answer arrives as
    /// `AudioNotice::InputPermission`.
    Pending,
    Granted,
    /// The user refused. Android may ask once more; the other platforms send
    /// the user to their settings.
    Denied,
}

impl fmt::Display for AudioInputPermission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Undetermined => "undetermined",
            Self::Pending => "pending",
            Self::Granted => "granted",
            Self::Denied => "denied",
        })
    }
}

/// Platforms without a microphone permission.
#[cfg(all(
    not(test),
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_arch = "wasm32"
    ))
))]
#[derive(Debug, Default)]
pub(super) struct Permission;

#[cfg(all(
    not(test),
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_arch = "wasm32"
    ))
))]
impl Permission {
    pub(super) fn poll(&mut self) -> Result<AudioInputPermission, String> {
        Ok(AudioInputPermission::Granted)
    }

    pub(super) fn request(&mut self) -> Result<(), crate::AudioError> {
        Ok(())
    }
}
