//! Engine-facing plumbing of the audio event script API: what this crate's
//! own traits need of it, and no script names.

/// Seal supertrait keeping extension traits in this crate implemented only for
/// the engine types they extend.
pub trait Sealed {}

impl Sealed for acacia_audio_clock::AudioClock {}
impl Sealed for acacia_audio_device::Audio {}
#[cfg(feature = "dimension-2d")]
impl Sealed for acacia_audio_mixer::components::AudioSource2D {}
#[cfg(feature = "dimension-3d")]
impl Sealed for acacia_audio_mixer::components::AudioSource3D {}
impl Sealed for acacia_audio_voice::voice::modulation::AudioModulation {}
