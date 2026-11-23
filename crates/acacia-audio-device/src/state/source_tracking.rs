use super::AudioSourceKey;
use super::AudioState;
use acacia_audio_core::memory::{table::Table, vector::DspVec, vector::Growth};
use acacia_audio_core::{AudioError, AudioMemory, VoiceId};
test_access! {

type Entry = (AudioSourceKey, DspVec<VoiceId>);
}

const MAX_STARTS: usize = acacia_audio_mixer::command::MAX_GROUP_VOICES + 1;

#[derive(Default)]
pub struct AudioSourceTracking(Table<AudioSourceKey, DspVec<VoiceId>>);
test_access! {

pub(super) struct PreparedSources {
    entries: Growth<Entry>,
    lists: [Option<(AudioSourceKey, Growth<VoiceId>)>; MAX_STARTS],
}
}

impl AudioSourceTracking {
    pub fn get(&self, key: &AudioSourceKey) -> Option<&[VoiceId]> {
        self.0.get(key).map(|voices| &**voices)
    }

    pub fn contains_key(&self, key: &AudioSourceKey) -> bool {
        self.0.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn keys(&self) -> impl Iterator<Item = &AudioSourceKey> {
        self.0.keys()
    }

    pub fn values(&self) -> impl Iterator<Item = &[VoiceId]> {
        self.0.values().map(|voices| &**voices)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&AudioSourceKey, &[VoiceId])> {
        self.0.iter().map(|(key, voices)| (key, &**voices))
    }
    test_access! {

        pub(super) fn prepare(
            &self,
            keys: impl Iterator<Item = AudioSourceKey>,
            memory: &AudioMemory,
        ) -> Result<PreparedSources, AudioError> {
            let mut counts: [Option<(AudioSourceKey, usize)>; MAX_STARTS] = [None; MAX_STARTS];
            for key in keys {
                if let Some((_, count)) = counts.iter_mut().flatten().find(|(seen, _)| *seen == key) {
                    *count += 1;
                } else {
                    *counts
                        .iter_mut()
                        .find(|entry| entry.is_none())
                        .expect("bounded source group") = Some((key, 1));
                }
            }
            let new_keys = counts
                .iter()
                .flatten()
                .filter(|(key, _)| !self.0.contains_key(key))
                .count();
            let entries = self.0.prepare_growth(new_keys, memory)?;
            let mut lists = std::array::from_fn(|_| None);
            for (slot, (key, count)) in counts.into_iter().flatten().enumerate() {
                let empty = DspVec::default();
                let voices = self.0.get(&key).unwrap_or(&empty);
                lists[slot] = Some((key, voices.prepare_growth(count, memory)?));
            }
            Ok(PreparedSources { entries, lists })
        }
    }

    pub(super) fn commit(&mut self, prepared: PreparedSources) {
        self.0.commit_growth(prepared.entries);
        for (key, growth) in prepared.lists.into_iter().flatten() {
            if let Some(voices) = self.0.get_mut(&key) {
                voices.commit_growth(growth);
            } else {
                let mut voices = DspVec::default();
                voices.commit_growth(growth);
                self.0.insert_reserved(key, voices);
            }
        }
    }
    test_access! {

        pub(super) fn push(&mut self, key: &AudioSourceKey, voice: VoiceId) {
            self.0
                .get_mut(key)
                .expect("prepared source list")
                .push_reserved(voice);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

impl std::ops::Index<&AudioSourceKey> for AudioSourceTracking {
    type Output = [VoiceId];
    fn index(&self, key: &AudioSourceKey) -> &Self::Output {
        self.get(key).expect("tracked source")
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl AudioState {}

#[cfg(test)]
#[path = "../tests/state/source_tracking.rs"]
pub(crate) mod tests;

pub trait AudioSourceTrackingInternal: Sized {
    fn retain(&mut self, keep: impl FnMut(&AudioSourceKey, &mut DspVec<VoiceId>) -> bool);
}

impl AudioSourceTrackingInternal for AudioSourceTracking {
    fn retain(&mut self, keep: impl FnMut(&AudioSourceKey, &mut DspVec<VoiceId>) -> bool) {
        self.0.retain(keep);
    }
}

pub trait AudioSourceTrackingBoundary2Internal: Sized {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn get_mut(&mut self, key: &AudioSourceKey) -> Option<&mut DspVec<VoiceId>>;

    #[cfg(any(
        any(test, feature = "test-support"),
        feature = "dimension-2d",
        feature = "dimension-3d"
    ))]
    fn remove(&mut self, key: &AudioSourceKey);
}

impl AudioSourceTrackingBoundary2Internal for AudioSourceTracking {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn get_mut(&mut self, key: &AudioSourceKey) -> Option<&mut DspVec<VoiceId>> {
        self.0.get_mut(key)
    }

    #[cfg(any(
        any(test, feature = "test-support"),
        feature = "dimension-2d",
        feature = "dimension-3d"
    ))]
    fn remove(&mut self, key: &AudioSourceKey) {
        self.0.remove(key);
    }
}

pub trait AudioStateInternal: Sized {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn stop_source_voices(&mut self, key: AudioSourceKey) -> bool;
}

impl AudioStateInternal for AudioState {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn stop_source_voices(&mut self, key: AudioSourceKey) -> bool {
        let mut index = 0;
        while let Some(voice) = self
            .tracked_audio_sources
            .get(&key)
            .and_then(|voices| voices.get(index))
            .copied()
        {
            if self
                .stop(voice, acacia_audio_mixer::voice::fade::Fade::NONE)
                .is_err()
            {
                index += 1;
                continue;
            }
            self.voice_pool.free(voice);
            self.tracked_audio_sources
                .get_mut(&key)
                .expect("tracked source")
                .remove(index);
        }
        if index == 0 {
            self.tracked_audio_sources.remove(&key);
        }
        index == 0
    }
}
