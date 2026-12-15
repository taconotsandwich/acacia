//! Microphone permission.
//!
//! Android, iOS, macOS 14 and later, and the browser let the user decide
//! whether an app may open the microphone. [`AudioInput::permission`]
//! reports where that stands, [`AudioInput::request_permission`] asks, and the
//! answer arrives as `AudioNotice::InputPermission` once the platform has it.
//! Linux and Windows have no such gate and always report `Granted`.
//! Each platform module exposes one `Permission` type with `poll`, which
//! reads the state the platform holds, and `request`, which asks the user.
//! [`AudioInput::permission`]: super::AudioInput::permission
//! [`AudioInput::request_permission`]: super::AudioInput::request_permission

use std::fmt;
use std::sync::Arc;

/// Failure when polling or watching microphone permission.
#[derive(Debug, Clone)]
pub enum PermissionError {
    WatchSpawnFailed(Arc<std::io::Error>),
    #[cfg(all(target_os = "android", not(test)))]
    Android(Arc<crate::android::AndroidAudioError>),
    QueryFailed(String),
}

impl From<std::io::Error> for PermissionError {
    fn from(error: std::io::Error) -> Self {
        Self::WatchSpawnFailed(Arc::new(error))
    }
}

#[cfg(all(target_os = "android", not(test)))]
impl From<crate::android::AndroidAudioError> for PermissionError {
    fn from(error: crate::android::AndroidAudioError) -> Self {
        Self::Android(Arc::new(error))
    }
}

impl PartialEq for PermissionError {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::WatchSpawnFailed(left), Self::WatchSpawnFailed(right)) => {
                left.kind() == right.kind() && left.to_string() == right.to_string()
            }
            #[cfg(all(target_os = "android", not(test)))]
            (Self::Android(left), Self::Android(right)) => left.to_string() == right.to_string(),
            (Self::QueryFailed(left), Self::QueryFailed(right)) => left == right,
            _ => false,
        }
    }
}

impl fmt::Display for PermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WatchSpawnFailed(error) => write!(f, "Nothing can watch the permission: {error}"),
            #[cfg(all(target_os = "android", not(test)))]
            Self::Android(error) => write!(f, "{error}"),
            Self::QueryFailed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for PermissionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WatchSpawnFailed(error) => Some(error.as_ref()),
            #[cfg(all(target_os = "android", not(test)))]
            Self::Android(error) => Some(error.as_ref()),
            Self::QueryFailed(_) => None,
        }
    }
}

#[cfg(any(target_os = "android", any(test, feature = "test-support")))]
#[cfg(feature = "test-support")]
pub mod android;

#[cfg(any(target_os = "android", any(test, feature = "test-support")))]
#[cfg(not(feature = "test-support"))]
pub(super) mod android;
#[cfg(all(not(any(test, feature = "test-support")), target_os = "android"))]
pub use android::set_android_activity;

#[cfg(all(
    not(any(test, feature = "test-support")),
    any(target_os = "ios", target_os = "macos")
))]
#[cfg(feature = "test-support")]
pub mod apple;

#[cfg(all(
    not(any(test, feature = "test-support")),
    any(target_os = "ios", target_os = "macos")
))]
#[cfg(not(feature = "test-support"))]
mod apple;

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/input/permission/fake.rs"]
#[cfg(feature = "test-support")]
pub mod fake;

#[cfg(any(test, feature = "test-support"))]
#[path = "../tests/input/permission/fake.rs"]
#[cfg(not(feature = "test-support"))]
pub(super) mod fake;

#[cfg(any(
    any(test, feature = "test-support"),
    target_os = "android",
    target_os = "ios",
    target_os = "macos"
))]
#[cfg(feature = "test-support")]
pub mod watch;

#[cfg(any(
    any(test, feature = "test-support"),
    target_os = "android",
    target_os = "ios",
    target_os = "macos"
))]
#[cfg(not(feature = "test-support"))]
mod watch;

#[cfg(all(not(any(test, feature = "test-support")), target_arch = "wasm32"))]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(all(not(any(test, feature = "test-support")), target_arch = "wasm32"))]
#[cfg(not(feature = "test-support"))]
mod web;

#[cfg(all(not(any(test, feature = "test-support")), target_os = "android"))]
pub(super) use android::Permission;
#[cfg(all(
    not(any(test, feature = "test-support")),
    any(target_os = "ios", target_os = "macos")
))]
pub(super) use apple::Permission;
#[cfg(any(test, feature = "test-support"))]
pub use fake::Permission;
#[cfg(all(not(any(test, feature = "test-support")), target_arch = "wasm32"))]
pub(super) use web::Permission;

/// Platforms without a microphone permission.
#[cfg(all(
    not(any(test, feature = "test-support")),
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
    not(any(test, feature = "test-support")),
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_arch = "wasm32"
    ))
))]
impl Permission {
    pub(super) fn poll(&mut self) -> Result<acacia_audio_core::AudioInputPermission, PermissionError> {
        Ok(acacia_audio_core::AudioInputPermission::Granted)
    }

    pub(super) fn request(&mut self) -> Result<(), acacia_audio_core::AudioError> {
        Ok(())
    }
}
