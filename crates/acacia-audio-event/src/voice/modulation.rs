pub use acacia_audio_mixer::voice::modulation::LfoWaveform;
pub use acacia_audio_mixer::voice::modulation::MAX_MODULATORS;
pub use acacia_audio_mixer::voice::modulation::ModulationCombination;
pub use acacia_audio_mixer::voice::modulation::ModulationTarget;
pub use acacia_audio_mixer::voice::modulation::Modulator;
pub use acacia_audio_mixer::voice::modulation::ModulatorAction;
pub use acacia_audio_mixer::voice::modulation::ModulatorHandle;
pub use acacia_audio_mixer::voice::modulation::ModulatorOwner;
pub use acacia_audio_mixer::voice::modulation::ModulatorSource;
pub use acacia_audio_mixer::voice::modulation::RecordedModulator;

#[cfg(test)]
#[path = "../tests/voice/modulation.rs"]
pub(crate) mod tests;
