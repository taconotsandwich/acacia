#[cfg(test)]
#[path = "../../analysis/onset_memory.rs"]
pub(crate) mod memory_tests;

#[cfg(test)]
#[path = "onset/detect.rs"]
pub(crate) mod detect;

#[cfg(test)]
use acacia_audio_core::AudioError;
#[cfg(test)]
pub(crate) use acacia_audio_mixer::analysis::onset::shared::OnsetShared;
#[cfg(test)]
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
