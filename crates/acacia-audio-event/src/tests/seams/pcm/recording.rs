pub use acacia_audio_mixer::pcm::recording::AudioRecordedClip;
pub use acacia_audio_mixer::pcm::recording::AudioRecording;
pub use acacia_audio_mixer::pcm::recording::AudioRecordingOptions;
pub use acacia_audio_mixer::pcm::recording::AudioRecordingStatus;

#[cfg(test)]
#[path = "../../recording_memory.rs"]
pub(crate) mod memory_tests;

#[cfg(test)]
use acacia_audio_core::{AudioClip, AudioError};
#[cfg(test)]
use acacia_audio_mixer::pcm::AudioPcmFormat;
#[cfg(test)]
use acacia_audio_mixer::pcm::{Shared, Tap};
#[cfg(test)]
use std::sync::Arc;
