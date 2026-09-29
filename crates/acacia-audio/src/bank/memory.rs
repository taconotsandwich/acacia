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
}

pub(super) struct SampleMemory {
    allocations: BTreeMap<(u8, usize), Allocation>,
    limit: u64,
    peak: u64,
    rejected: u64,
}

impl Default for SampleMemory {
    fn default() -> Self {
        Self {
            allocations: BTreeMap::new(),
            limit: u64::MAX,
            peak: 0,
            rejected: 0,
        }
    }
}

impl SampleMemory {
    pub(super) fn untracked_bytes(&self, clip: &AudioClip) -> u64 {
        Payload::from_clip(clip)
            .filter(|payload| !self.allocations.contains_key(&payload.key()))
            .map_or(0, |_| clip.sample_bytes())
    }

    pub(super) fn allocate_clip(
        &mut self,
        working_bytes: u64,
        build: impl FnOnce() -> Result<AudioClip, AudioError>,
    ) -> Result<AudioClip, AudioError> {
        self.reserve_working(working_bytes)?;
        let clip = build()?;
        if self.untracked_bytes(&clip) > working_bytes {
            return Err(super::invalid("clip exceeded its memory reservation"));
        }
        self.admit([&clip])?;
        Ok(clip)
    }

    pub(super) fn reserve_working(&mut self, bytes: u64) -> Result<(), AudioError> {
        let resident = self.collect().resident_bytes();
        self.check_available(resident, bytes)?;
        self.peak = self.peak.max(resident + bytes);
        Ok(())
    }

    pub(super) fn collect(&mut self) -> AudioSampleMemory {
        // Dropping the weak reference also releases the Arc backing storage
        // after its last strong owner has gone. Never run this on the mixer.
        self.allocations
            .retain(|_, allocation| allocation.payload.alive());
        let mut result = AudioSampleMemory {
            limit_bytes: self.limit,
            pcm_bytes: 0,
            encoded_bytes: 0,
            peak_bytes: self.peak,
            rejected_allocations: self.rejected,
        };
        for allocation in self.allocations.values() {
            match allocation.payload {
                Payload::Pcm(_) => result.pcm_bytes += allocation.bytes,
                Payload::Encoded(_) => result.encoded_bytes += allocation.bytes,
            }
        }
        result
    }

    pub(super) fn set_limit(&mut self, bytes: u64) -> Result<(), AudioError> {
        let resident = self.collect().resident_bytes();
        if resident > bytes {
            return Err(AudioError::SampleMemoryBudget {
                requested: resident,
                available: bytes,
            });
        }
        self.limit = bytes;
        Ok(())
    }

    pub(super) fn admit<'a>(
        &mut self,
        clips: impl IntoIterator<Item = &'a AudioClip>,
    ) -> Result<(), AudioError> {
        let resident = self.collect().resident_bytes();
        let mut pending = BTreeMap::new();
        for clip in clips {
            if let Some(payload) = Payload::from_clip(clip) {
                let key = payload.key();
                if !self.allocations.contains_key(&key) {
                    pending.entry(key).or_insert(Allocation {
                        payload,
                        bytes: clip.sample_bytes(),
                    });
                }
            }
        }
        let bytes = pending
            .values()
            .try_fold(0_u64, |total, entry| total.checked_add(entry.bytes));
        let Some(bytes) = bytes else {
            return Err(super::invalid("sample residency size overflow"));
        };
        self.check_available(resident, bytes)?;
        self.peak = self.peak.max(resident + bytes);
        self.allocations.extend(pending);
        Ok(())
    }

    pub(super) fn check_available(&mut self, resident: u64, bytes: u64) -> Result<(), AudioError> {
        let available = self.limit.saturating_sub(resident);
        if bytes > available {
            self.rejected = self.rejected.saturating_add(1);
            return Err(AudioError::SampleMemoryBudget {
                requested: bytes,
                available,
            });
        }
        Ok(())
    }
}
