//! The registry of PCM subscriptions, streams and recordings the managed
//! bridge hands out by id.

#[cfg(feature = "wav")]
use crate::file_recording;
use crate::{AudioPcmSubscription, push, recording};
use std::sync::atomic::Ordering;

#[derive(Default)]
pub struct ManagedSubscriptions {
    pub streams: std::collections::BTreeMap<u64, std::sync::Mutex<push::AudioPcmStream>>,
    pub entries: std::collections::BTreeMap<u64, std::sync::Mutex<AudioPcmSubscription>>,
    pub recordings: std::collections::BTreeMap<u64, std::sync::Mutex<recording::AudioRecording>>,
    #[cfg(feature = "wav")]
    pub file_recordings: std::collections::BTreeMap<u64, std::sync::Mutex<file_recording::AudioFileRecording>>,
}
impl acacia_ecs::Resource for ManagedSubscriptions {}

impl ManagedSubscriptions {
    pub fn insert_stream(&mut self, stream: push::AudioPcmStream) -> u64 {
        let id = Self::next_id();
        self.streams.insert(id, std::sync::Mutex::new(stream));
        id
    }
    pub fn insert(&mut self, subscription: AudioPcmSubscription) -> u64 {
        let id = Self::next_id();
        self.entries.insert(id, std::sync::Mutex::new(subscription));
        id
    }

    pub fn insert_recording(&mut self, recording: recording::AudioRecording) -> u64 {
        let id = Self::next_id();
        self.recordings.insert(id, std::sync::Mutex::new(recording));
        id
    }
    #[cfg(feature = "wav")]
    pub fn insert_file_recording(&mut self, recording: file_recording::AudioFileRecording) -> u64 {
        let id = Self::next_id();
        self.file_recordings.insert(id, std::sync::Mutex::new(recording));
        id
    }
    fn next_id() -> u64 {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("PCM subscription id space exhausted")
    }
}

#[cfg(all(test, feature = "wav"))]
#[path = "tests/managed.rs"]
mod tests;
