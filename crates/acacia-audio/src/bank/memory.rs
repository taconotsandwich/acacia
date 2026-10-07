use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use crate::{AudioClip, AudioClipData, AudioError};

/// Sample payloads admitted to this audio runtime. Metadata, DSP working
/// buffers, decoder internals and separately bounded stream/recording rings
/// are not sample residency. Shared payloads are counted once until their
/// final owner releases them, including owners outside the bank registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioSampleMemory {
    pub limit_bytes: u64,
    pub pcm_bytes: u64,
    pub encoded_bytes: u64,
    /// Highest resident payload plus admitted decode reservation. This is a
    /// budget high-water mark, including headroom, not a measured heap peak.
    pub peak_bytes: u64,
    pub rejected_allocations: u64,
}

impl AudioSampleMemory {
    pub fn resident_bytes(self) -> u64 {
        self.pcm_bytes + self.encoded_bytes
    }
}

enum Payload {
    Pcm(Weak<[f32]>),
    Encoded(Weak<[u8]>),
}

impl Payload {
    fn from_clip(clip: &AudioClip) -> Option<Self> {
        match &clip.data {
            AudioClipData::Buffer(samples) if !samples.is_empty() => {
                Some(Self::Pcm(Arc::downgrade(samples)))
            }
            AudioClipData::Streaming {
                encoded: Some(bytes),
                ..
            } if !bytes.is_empty() => Some(Self::Encoded(Arc::downgrade(bytes))),
            _ => None,
        }
    }

    fn key(&self) -> (u8, usize) {
        match self {
            Self::Pcm(value) => (0, value.as_ptr().cast::<f32>() as usize),
            Self::Encoded(value) => (1, value.as_ptr().cast::<u8>() as usize),
        }
    }

    fn alive(&self) -> bool {
        match self {
            Self::Pcm(value) => value.strong_count() != 0,
            Self::Encoded(value) => value.strong_count() != 0,
        }
    }
}

struct Allocation {
    payload: Payload,
    bytes: u64,
    _reservation: crate::memory::MemoryReservation,
}

#[derive(Default)]
pub(crate) struct SampleMemory {
    allocations: BTreeMap<(u8, usize), Allocation>,
    pub(crate) budget: crate::memory::MemoryBudget,
}

impl SampleMemory {
    pub(crate) fn untracked_bytes(&self, clip: &AudioClip) -> u64 {
        Payload::from_clip(clip)
            .filter(|payload| !self.allocations.contains_key(&payload.key()))
            .map_or(0, |_| clip.sample_bytes())
    }

    pub(crate) fn allocate_clip(
        &mut self,
        working_bytes: u64,
        initial: Option<crate::memory::MemoryReservation>,
        build: impl FnOnce() -> Result<AudioClip, AudioError>,
    ) -> Result<AudioClip, AudioError> {
        self.collect();
        let mut reservation = if let Some(mut initial) = initial {
            initial.grow_to(working_bytes)?;
            initial
        } else {
            self.reserve_working(working_bytes)?
        };
        let clip = build()?;
        if self.untracked_bytes(&clip) > working_bytes {
            return Err(super::invalid("clip exceeded its memory reservation"));
        }
        if let Some(payload) = Payload::from_clip(&clip) {
            self.allocations
                .entry(payload.key())
                .or_insert_with(|| Allocation {
                    payload,
                    bytes: clip.sample_bytes(),
                    _reservation: reservation.split(clip.sample_bytes()),
                });
        }
        Ok(clip)
    }

    pub(crate) fn reserve_working(
        &mut self,
        bytes: u64,
    ) -> Result<crate::memory::MemoryReservation, AudioError> {
        self.collect();
        self.budget
            .reserve(crate::AudioMemoryCategory::Samples, bytes)
    }

    pub(crate) fn collect(&mut self) -> AudioSampleMemory {
        self.allocations
            .retain(|_, allocation| allocation.payload.alive());
        let usage = self.budget.usage(Some(crate::AudioMemoryCategory::Samples));
        let mut result = AudioSampleMemory {
            limit_bytes: usage.limit_bytes,
            pcm_bytes: 0,
            encoded_bytes: 0,
            peak_bytes: usage.peak_bytes,
            rejected_allocations: usage.rejected_allocations,
        };
        for allocation in self.allocations.values() {
            match allocation.payload {
                Payload::Pcm(_) => result.pcm_bytes += allocation.bytes,
                Payload::Encoded(_) => result.encoded_bytes += allocation.bytes,
            }
        }
        result
    }

    pub(crate) fn admit<'a>(
        &mut self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
    ) -> Result<(), AudioError> {
        self.collect();
        let mut pending = BTreeMap::new();
        for clip in clips {
            if let Some(payload) = Payload::from_clip(clip) {
                let key = payload.key();
                if !self.allocations.contains_key(&key) {
                    pending.entry(key).or_insert((payload, clip.sample_bytes()));
                }
            }
        }
        let bytes = pending
            .values()
            .try_fold(0_u64, |total, (_, bytes)| total.checked_add(*bytes))
            .ok_or_else(|| super::invalid("sample residency size overflow"))?;
        let mut reservation = self
            .budget
            .reserve(crate::AudioMemoryCategory::Samples, bytes)?;
        self.allocations
            .extend(pending.into_iter().map(|(key, (payload, bytes))| {
                (
                    key,
                    Allocation {
                        payload,
                        bytes,
                        _reservation: reservation.split(bytes),
                    },
                )
            }));
        Ok(())
    }
}
