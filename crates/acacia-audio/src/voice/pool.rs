use crate::VoiceId;
use crate::voice::scoring::VirtualVoice;
use crate::voice::source::VoiceState;

/// Default upper bound on the total number of virtual voices in the pool.
pub const DEFAULT_MAX_VIRTUAL_VOICES: usize = 512;

#[derive(Debug)]
pub struct VoicePool {
    pub virtual_voices: Vec<VirtualVoice>,
    pub max_virtual_voices: usize,
    next_id: u32,
}

pub(crate) struct VoiceAllocation {
    pub(crate) id: VoiceId,
    evicted: Option<EvictedVoice>,
}

impl VoiceAllocation {
    pub(crate) fn evicted_voice(&self) -> Option<VoiceId> {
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
        Self {
            virtual_voices: Vec::new(),
            max_virtual_voices,
            next_id: 0,
        }
    }

    /// Allocate a new voice and return its ID.
    ///
    /// If the number of active (non-Inactive) voices has reached `max_virtual_voices`,
    /// the lowest-priority voice is evicted to make room -- but only if the incoming
    /// voice has higher priority than the weakest existing voice. Returns `None` if
    /// the pool is full and the incoming voice would not outrank any existing voice.
    pub fn allocate(&mut self, voice: VirtualVoice) -> Option<VoiceId> {
        self.allocate_reversible(voice)
            .map(|allocation| allocation.id)
    }

    pub(crate) fn allocate_reversible(
        &mut self,
        mut voice: VirtualVoice,
    ) -> Option<VoiceAllocation> {
        let active_count = self.virtual_count();
        let mut evicted = None;
        if active_count >= self.max_virtual_voices {
            // Evict the lowest-priority active voice.
            // Priority is u8 where higher value = higher priority, so evict the min.
            let (evict_idx, evict_voice) = self
                .virtual_voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.state != VoiceState::Inactive && !v.protected)
                .min_by_key(|(_, v)| v.priority)?;
            // Only evict if the incoming voice has strictly higher priority.
            if voice.priority <= evict_voice.priority {
                return None;
            }
            evicted = Some(EvictedVoice {
                voice: self.virtual_voices.swap_remove(evict_idx),
                virtual_index: evict_idx,
            });
        }

        let id = VoiceId(self.next_id);
        self.next_id += 1;
        voice.id = id;
        self.virtual_voices.push(voice);
        Some(VoiceAllocation { id, evicted })
    }

    pub(crate) fn rollback(&mut self, allocation: VoiceAllocation) {
        self.free(allocation.id);
        let Some(evicted) = allocation.evicted else {
            return;
        };
        let virtual_index = evicted.virtual_index.min(self.virtual_voices.len());
        self.virtual_voices.insert(virtual_index, evicted.voice);
    }

    /// Free a voice by ID, removing it from the pool.
    pub fn free(&mut self, id: VoiceId) {
        self.virtual_voices.retain(|v| v.id != id);
    }

    pub fn virtual_count(&self) -> usize {
        self.virtual_voices
            .iter()
            .filter(|v| v.state != VoiceState::Inactive)
            .count()
    }
}

#[cfg(test)]
#[path = "../tests/voice/pool/mod.rs"]
mod tests;
