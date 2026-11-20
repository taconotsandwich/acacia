pub use acacia_audio_mixer::input::processing::AudioInputProcessingCapabilities;
pub use acacia_audio_mixer::input::processing::AudioInputProcessingMode;
pub use acacia_audio_mixer::input::processing::AudioInputProcessingOptions;
pub use acacia_audio_mixer::input::processing::AudioInputProcessingState;
pub use acacia_audio_mixer::input::processing::AudioInputProcessingStatus;

#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
#[cfg(feature = "test-support")]
pub mod apple;

#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
#[cfg(not(feature = "test-support"))]
pub(crate) mod apple;

use acacia_audio_core::AudioError;

pub(super) fn capabilities() -> Result<AudioInputProcessingCapabilities, AudioError> {
    #[cfg(target_arch = "wasm32")]
    {
        super::web::processing::capabilities()
    }
    #[cfg(all(target_os = "android", not(test)))]
    {
        super::android::capabilities()
    }
    #[cfg(target_os = "ios")]
    {
        Ok(super::ios::processing::capabilities())
    }
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "ios"),
        any(not(target_os = "android"), test)
    ))]
    {
        Ok(AudioInputProcessingCapabilities::default())
    }
}
test_access! {

/// A session-wide control must satisfy every capture's hard requirements.
#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
pub(super) fn shared_echo_preference(
    modes: impl Iterator<Item = AudioInputProcessingMode>,
) -> Result<bool, AudioError> {
    use AudioInputProcessingMode::{Preferred, RequireDisabled, Required};
    let (mut prefer, mut required, mut forbidden) = (false, false, false);
    for mode in modes {
        prefer |= matches!(mode, Preferred | Required);
        required |= mode == Required;
        forbidden |= mode == RequireDisabled;
    }
    if required && forbidden {
        return Err(AudioError::InvalidParameter {
            name: "echo_cancellation",
            reason: "another input requires the opposite session-wide setting",
        });
    }
    Ok(prefer && !forbidden)
}
}
