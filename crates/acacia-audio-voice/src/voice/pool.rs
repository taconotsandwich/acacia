use crate::voice::scoring::VirtualVoice;
use crate::voice::source::AudioPlaybackState;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_core::{AudioError, AudioMemory, AudioVoiceId};

/// Default upper bound on the total number of virtual voices in the pool.
pub const DEFAULT_MAX_VIRTUAL_VOICES: usize = 512;

pub struct VoicePool {
    pub virtual_voices: DspVec<VirtualVoice>,
    memory: AudioMemory,
    pub max_virtual_voices: usize,
    /// The id of the next voice. Zero is never a voice: C# reads it as an
    /// empty handle.
    next_id: u32,
}

impl std::fmt::Debug for VoicePool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoicePool")
            .field("virtual_voices", &self.virtual_voices)
            .field("max_virtual_voices", &self.max_virtual_voices)
            .field("next_id", &self.next_id)
            .finish_non_exhaustive()
    }
}

pub struct VoiceAllocation {
    pub id: AudioVoiceId,
    evicted: Option<EvictedVoice>,
    previous: Option<DspVec<VirtualVoice>>,
}

impl VoiceAllocation {
    pub fn evicted_voice(&self) -> Option<AudioVoiceId> {
        self.evicted.as_ref().map(|evicted| evicted.voice.id)
    }
}

struct EvictedVoice {
    voice: VirtualVoice,
    virtual_index: usize,
}

impl Default for VoicePool {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_VIRTUAL_VOICES)
    }
}

impl VoicePool {
    pub fn new(max_virtual_voices: usize) -> Self {
        Self::with_memory(max_virtual_voices, AudioMemory::default())
    }

    /// Allocate a new voice and return its ID.
    ///
    /// If the number of active (playing or paused) voices has reached `max_virtual_voices`,
    /// the lowest-priority voice is evicted to make room -- but only if the incoming
    /// voice has higher priority than the weakest existing voice. Returns `AudioError::NoVoiceSlot` if
    /// the pool is full and the incoming voice would not outrank any existing voice.
    pub fn allocate(&mut self, voice: VirtualVoice) -> Result<AudioVoiceId, AudioError> {
        self.allocate_reversible(voice).map(|allocation| allocation.id)
    }

    /// Free a voice by ID, removing it from the pool.
    pub fn free(&mut self, id: AudioVoiceId) {
        self.virtual_voices.retain(|v| v.id != id);
    }

    pub fn virtual_count(&self) -> usize {
        self.virtual_voices
            .iter()
            .filter(|v| v.state != AudioPlaybackState::Invalid)
            .count()
    }
}

#[cfg(test)]
#[path = "../tests/voice/pool/mod.rs"]
mod tests;

pub trait VoicePoolInternal: Sized {
    fn allocate_reversible(&mut self, voice: VirtualVoice) -> Result<VoiceAllocation, AudioError>;

    fn checkpoint(&mut self) -> Result<DspVec<VirtualVoice>, AudioError>;

    fn prepare_restore(&mut self, count: usize) -> Result<(), AudioError>;

    fn rollback(&mut self, allocation: VoiceAllocation);

    fn with_memory(max_virtual_voices: usize, memory: AudioMemory) -> Self;
}

impl VoicePoolInternal for VoicePool {
    fn allocate_reversible(&mut self, mut voice: VirtualVoice) -> Result<VoiceAllocation, AudioError> {
        let active_count = self.virtual_count();
        let mut evicted = None;
        if active_count >= self.max_virtual_voices {
            // Evict the lowest-priority active voice.
            // Priority is u8 where higher value = higher priority, so evict the min.
            let (evict_idx, evict_voice) = self
                .virtual_voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.state != AudioPlaybackState::Invalid && !v.protected)
                .min_by_key(|(_, v)| v.priority)
                .ok_or(AudioError::NoVoiceSlot)?;
            // Only evict if the incoming voice has strictly higher priority.
            if voice.priority <= evict_voice.priority {
                return Err(AudioError::NoVoiceSlot);
            }
            evicted = Some(EvictedVoice {
                voice: self.virtual_voices.swap_remove(evict_idx),
                virtual_index: evict_idx,
            });
        }

        let previous = if evicted.is_none() {
            let storage = self.virtual_voices.prepare_growth(1, &self.memory)?;
            self.virtual_voices.install_growth(storage)
        } else {
            None
        };
        let id = AudioVoiceId::from_raw(self.next_id);
        self.next_id += 1;
        voice.id = id;
        self.virtual_voices.push_reserved(voice);
        Ok(VoiceAllocation { id, evicted, previous })
    }

    fn checkpoint(&mut self) -> Result<DspVec<VirtualVoice>, AudioError> {
        let candidate = self.virtual_voices.copy(&self.memory)?;
        Ok(std::mem::replace(&mut self.virtual_voices, candidate))
    }

    fn prepare_restore(&mut self, count: usize) -> Result<(), AudioError> {
        let storage = self.virtual_voices.prepare_growth(count, &self.memory)?;
        self.virtual_voices.commit_growth(storage);
        Ok(())
    }

    fn rollback(&mut self, allocation: VoiceAllocation) {
        self.free(allocation.id);
        if let Some(evicted) = allocation.evicted {
            let virtual_index = evicted.virtual_index.min(self.virtual_voices.len());
            self.virtual_voices.push_reserved(evicted.voice);
            let last = self.virtual_voices.len() - 1;
            self.virtual_voices.swap(virtual_index, last);
        }
        if let Some(previous) = allocation.previous {
            self.virtual_voices.rollback_growth(previous);
        }
    }

    fn with_memory(max_virtual_voices: usize, memory: AudioMemory) -> Self {
        Self {
            virtual_voices: DspVec::retaining_capacity(),
            memory,
            max_virtual_voices,
            next_id: 1,
        }
    }
}
