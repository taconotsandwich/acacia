//! Taps as a checkpoint records them: what each line holds and where each tap
//! has got to, so a tail in progress replays from where the capture began.
//!
//! The audio thread serializes this, so the borrowed form holds no buffer.

use acacia_audio_spatial::RecordedOcclusionFilterInternal;
use serde::Serializer;
use serde::ser::SerializeSeq;

use super::*;
use acacia_audio_spatial::spatial::occlusion::RecordedOcclusionFilter;

struct Sequence<'a, T, F>(&'a [T], F);

impl<'a, T, R, F> Serialize for Sequence<'a, T, F>
where
    F: Fn(&'a T) -> R,
    R: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for item in self.0 {
            sequence.serialize_element(&(self.1)(item))?;
        }
        sequence.end()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceTaps<T = Vec<VoiceTap>> {
    pub voice: VoiceId,
    pub taps: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTap<H = Vec<f32>> {
    pub id: u32,
    pub listener: u8,
    pub path: VoicePath,
    pub delay: f32,
    pub target_delay: f32,
    pub level: f32,
    pub target_level: f32,
    pub occlusion: Option<OcclusionParams>,
    pub filter: RecordedOcclusionFilter<H>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedReflectionLine<S = Vec<f32>, T = Vec<RecordedTap>> {
    pub voice: Option<VoiceId>,
    pub seen: u64,
    pub written: bool,
    pub write: usize,
    /// Empty until something was written, so a silent line costs nothing.
    pub samples: S,
    pub taps: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedReflections<E = Vec<RecordedVoiceTaps>, L = Vec<RecordedReflectionLine>> {
    pub limits: ReflectionLimits,
    pub generation: u64,
    pub entries: E,
    pub lines: L,
}

impl VoiceEntry {
    fn recorded(&self) -> RecordedVoiceTaps<&[VoiceTap]> {
        RecordedVoiceTaps {
            voice: self.voice,
            taps: &self.taps,
        }
    }
}

impl TapState {
    fn recorded(&self) -> RecordedTap<&[f32]> {
        RecordedTap {
            id: self.id,
            listener: self.listener,
            path: self.path,
            delay: self.delay,
            target_delay: self.target_delay,
            level: self.level,
            target_level: self.target_level,
            occlusion: self.occlusion,
            filter: self.filter.recorded(),
        }
    }
}

impl ReflectionLine {
    fn recorded(&self) -> RecordedReflectionLine<&[f32], impl Serialize + '_> {
        RecordedReflectionLine {
            voice: self.voice,
            seen: self.seen,
            written: self.written,
            write: self.write,
            samples: if self.written { &self.samples } else { &[] },
            taps: Sequence(&self.taps, TapState::recorded),
        }
    }

    fn restore(
        &mut self,
        recorded: RecordedReflectionLine,
        max_delay: u32,
    ) -> Result<(), AudioError> {
        let held = if recorded.written {
            self.samples.len()
        } else {
            0
        };
        if recorded.samples.len() != held
            || recorded.write >= self.samples.len()
            || recorded.taps.len() > self.taps.capacity()
            || !recorded.samples.iter().all(|sample| sample.is_finite())
        {
            return Err(invalid());
        }
        self.samples[..held].copy_from_slice(&recorded.samples);
        self.voice = recorded.voice;
        self.seen = recorded.seen;
        self.written = recorded.written;
        self.write = recorded.write;
        for tap in recorded.taps {
            self.taps.push_reserved(tap.prepare(max_delay)?);
        }
        Ok(())
    }
}

impl RecordedTap {
    test_access! {
        fn prepare(self, max_delay: u32) -> Result<TapState, AudioError> {
            VoiceTap {
                id: self.id,
                listener: self.listener,
                path: self.path,
                delay_frames: 0,
            }
            .validate()?;
            let delays = 0.0..=max_delay as f32;
            if !delays.contains(&self.delay)
                || !delays.contains(&self.target_delay)
                || !(0.0..=1.0).contains(&self.level)
                || (self.target_level != 0.0 && self.target_level != 1.0)
            {
                return Err(invalid());
            }
            if let Some(occlusion) = &self.occlusion {
                occlusion.validate()?;
            }
            Ok(TapState {
                id: self.id,
                listener: self.listener,
                path: self.path,
                delay: self.delay,
                target_delay: self.target_delay,
                level: self.level,
                target_level: self.target_level,
                occlusion: self.occlusion,
                filter: self.filter.prepare()?,
            })
        }
    }
}

impl RecordedReflections {
    test_access! {
        /// Storage holding what was recorded, for a mixer of `slots` physical voices
        /// rendering blocks up to `max_frames`.
        pub(crate) fn prepare(
            self,
            slots: usize,
            max_frames: usize,
            memory: &AudioMemory,
        ) -> Result<ReflectionStorage, AudioError> {
            let mut storage = ReflectionStorage::new(self.limits, memory)?;
            if !storage.fits(slots, max_frames)
                || self.lines.len() != storage.lines.len()
                || self.entries.len() > storage.entries.capacity()
            {
                return Err(invalid());
            }
            for entry in self.entries {
                entry.taps.iter().try_for_each(VoiceTap::validate)?;
                storage.entries.push_reserved(VoiceEntry {
                    voice: entry.voice,
                    taps: entry.taps.into_boxed_slice(),
                });
            }
            for (line, recorded) in storage.lines.iter_mut().zip(self.lines) {
                line.restore(recorded, self.limits.delay_frames)?;
            }
            storage.generation = self.generation;
            Ok(storage)
        }
    }
}

impl ReflectionStorage {
    pub(in crate::mixer::state) fn recorded(
        &self,
    ) -> RecordedReflections<impl Serialize + '_, impl Serialize + '_> {
        RecordedReflections {
            limits: self.limits,
            generation: self.generation,
            entries: Sequence(&self.entries, VoiceEntry::recorded),
            lines: Sequence(&self.lines, ReflectionLine::recorded),
        }
    }
}
test_access! {

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "recorded reflections",
        reason: "lines, samples, or taps do not fit the recorded limits",
    }
}
}
