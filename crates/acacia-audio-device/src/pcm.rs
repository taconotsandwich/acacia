pub use acacia_audio_mixer::pcm::AudioPcmFormat;
pub use acacia_audio_mixer::pcm::AudioPcmOptions;
pub use acacia_audio_mixer::pcm::AudioPcmStatus;
pub use acacia_audio_mixer::pcm::AudioPcmSubscription;
#[cfg(feature = "ffi")]
use std::sync::atomic::Ordering;

pub use acacia_audio_mixer::pcm::*;

#[cfg(test)]
#[path = "tests/pcm.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tests/pcm_memory.rs"]
pub(crate) mod memory_tests;

#[cfg(feature = "ffi")]
#[derive(Default)]
pub struct ManagedSubscriptions {
    pub(crate) streams: std::collections::BTreeMap<u64, std::sync::Mutex<push::AudioPcmStream>>,
    pub(crate) entries: std::collections::BTreeMap<u64, std::sync::Mutex<AudioPcmSubscription>>,
    pub(crate) recordings:
        std::collections::BTreeMap<u64, std::sync::Mutex<recording::AudioRecording>>,
    #[cfg(feature = "wav")]
    pub(crate) file_recordings:
        std::collections::BTreeMap<u64, std::sync::Mutex<file_recording::AudioFileRecording>>,
}
#[cfg(feature = "ffi")]
impl acacia_ecs::Resource for ManagedSubscriptions {}

#[cfg(feature = "ffi")]
impl ManagedSubscriptions {
    pub(crate) fn insert_stream(&mut self, stream: push::AudioPcmStream) -> u64 {
        let id = Self::next_id();
        self.streams.insert(id, std::sync::Mutex::new(stream));
        id
    }
    test_access! {
        pub(crate) fn insert(&mut self, subscription: AudioPcmSubscription) -> u64 {
            let id = Self::next_id();
            self.entries.insert(id, std::sync::Mutex::new(subscription));
            id
        }
    }

    pub(crate) fn insert_recording(&mut self, recording: recording::AudioRecording) -> u64 {
        let id = Self::next_id();
        self.recordings.insert(id, std::sync::Mutex::new(recording));
        id
    }
    #[cfg(feature = "wav")]
    pub(crate) fn insert_file_recording(
        &mut self,
        recording: file_recording::AudioFileRecording,
    ) -> u64 {
        let id = Self::next_id();
        self.file_recordings
            .insert(id, std::sync::Mutex::new(recording));
        id
    }
    fn next_id() -> u64 {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("PCM subscription id space exhausted")
    }
}

#[cfg(test)]
use crate::{AudioError, AudioTimestampSource, DspClock};
#[cfg(test)]
use std::sync::Arc;
