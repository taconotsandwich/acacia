//! Engine-facing plumbing for `acacia-audio-event` that stays outside the game
//! script API.

/// Seal supertrait keeping extension traits in this crate implemented only for
/// the engine types they extend.
#[cfg(feature = "native-scripts")]
pub trait Sealed {}

#[cfg(feature = "native-scripts")]
impl Sealed for acacia_audio_device::Audio {}
