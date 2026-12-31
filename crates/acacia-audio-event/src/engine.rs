//! Engine-facing plumbing of the audio event script API: what this crate's
//! own traits need of it, and no script names.

/// Seal supertrait keeping extension traits in this crate implemented only for
/// the engine types they extend.
pub trait Sealed {}

impl Sealed for acacia_audio_device::Audio {}
impl Sealed for acacia_audio_voice::voice::modulation::AudioModulation {}
