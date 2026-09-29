use crate::VoiceId;
use crate::spatial::ListenerState;
use crate::voice::scoring::{VirtualVoice, compute_voice_score};
use crate::voice::source::VoiceState;

/// Default upper bound on the total number of virtual voices in the pool.
pub const DEFAULT_MAX_VIRTUAL_VOICES: usize = 512;

#[derive(Debug)]
pub struct VoicePool {
    pub virtual_voices: Vec<VirtualVoice>,
    pub physical_slots: Vec<VoiceId>,
    pub max_physical: usize,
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
    physical_index: Option<usize>,
}

impl VoicePool {
    pub fn new(max_physical: usize) -> Self {
        Self {
            virtual_voices: Vec::new(),
            physical_slots: Vec::new(),
            max_physical,
            max_virtual_voices: DEFAULT_MAX_VIRTUAL_VOICES,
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
            let evicted_id = self.virtual_voices[evict_idx].id;
            let physical_index = self
                .physical_slots
                .iter()
                .position(|voice_id| *voice_id == evicted_id);
            if let Some(index) = physical_index {
                self.physical_slots.remove(index);
            }
            evicted = Some(EvictedVoice {
                voice: self.virtual_voices.swap_remove(evict_idx),
                virtual_index: evict_idx,
                physical_index,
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
        let voice_id = evicted.voice.id;
        self.virtual_voices.insert(virtual_index, evicted.voice);
        if let Some(physical_index) = evicted.physical_index {
            self.physical_slots
                .insert(physical_index.min(self.physical_slots.len()), voice_id);
        }
    }

    /// Free a voice by ID, removing it from the pool.
    pub fn free(&mut self, id: VoiceId) {
        self.virtual_voices.retain(|v| v.id != id);
        self.physical_slots.retain(|&slot_id| slot_id != id);
    }

    /// Score all active voices and assign top N to physical slots.
    /// The rest become Virtualized.
    pub fn update_physical(&mut self, listener: &ListenerState) {
        // Score active (non-Inactive) voices
        let mut scored: Vec<(usize, f32)> = self
            .virtual_voices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.state != VoiceState::Inactive)
            .map(|(i, v)| (i, compute_voice_score(v, listener)))
            .collect();

        // Sort descending by score. NaN scores sort last (lowest priority).
        // total_cmp places NaN above +inf, so we flip NaN to -inf for sorting.
        let sort_key = |score: &f32| -> f32 {
            if score.is_nan() {
                f32::NEG_INFINITY
            } else {
                *score
            }
        };
        scored.sort_by(|a, b| sort_key(&b.1).total_cmp(&sort_key(&a.1)));

        self.physical_slots.clear();

        for (rank, &(idx, _)) in scored.iter().enumerate() {
            if rank < self.max_physical {
                // Promote to physical (keep Playing/Paused state)
                if self.virtual_voices[idx].state == VoiceState::Virtualized {
                    self.virtual_voices[idx].state = VoiceState::Playing;
                }
                self.physical_slots.push(self.virtual_voices[idx].id);
            } else {
                // Demote to virtualized
                if self.virtual_voices[idx].state == VoiceState::Playing {
                    self.virtual_voices[idx].state = VoiceState::Virtualized;
                }
            }
        }
    }

    pub fn active_physical(&self) -> &[VoiceId] {
        &self.physical_slots
    }

    pub fn virtual_count(&self) -> usize {
        self.virtual_voices
            .iter()
            .filter(|v| v.state != VoiceState::Inactive)
            .count()
    }

    pub fn physical_count(&self) -> usize {
        self.physical_slots.len()
    }
}

#[cfg(test)]
#[path = "../tests/voice/pool/mod.rs"]
mod tests;
