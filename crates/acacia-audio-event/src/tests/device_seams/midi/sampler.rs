pub use acacia_audio_mixer::midi::sampler::MidiSamplerOptions;
pub use acacia_audio_mixer::midi::sampler::Sampler;

#[cfg(test)]
#[path = "../../midi/sampler.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../../seams/midi/sampler/queue.rs"]
pub(crate) mod queue;

#[cfg(test)]
#[path = "../../seams/midi/sampler/recording.rs"]
pub(crate) mod recording;

#[cfg(test)]
use crate::{MidiFileTimeline, MidiSampleBank};
#[cfg(test)]
use acacia_audio_core::AudioError;
#[cfg(test)]
use acacia_audio_core::memory::AudioMemoryInternal;
