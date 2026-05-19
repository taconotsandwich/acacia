use crate::spatial::ListenerState;
use crate::voice::scoring::{compute_voice_score, VirtualVoice};
use crate::voice::source::VoiceState;
use crate::VoiceId;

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
    pub fn allocate(&mut self, mut voice: VirtualVoice) -> Option<VoiceId> {
        let active_count = self.virtual_count();
        if active_count >= self.max_virtual_voices {
            // Evict the lowest-priority active voice.
            // Priority is u8 where higher value = higher priority, so evict the min.
            if let Some((evict_idx, evict_voice)) = self
                .virtual_voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.state != VoiceState::Inactive)
                .min_by_key(|(_, v)| v.priority)
            {
                // Only evict if the incoming voice has strictly higher priority.
                if voice.priority <= evict_voice.priority {
                    return None;
                }
                self.physical_slots
                    .retain(|&id| id != self.virtual_voices[evict_idx].id);
                self.virtual_voices.swap_remove(evict_idx);
            }
        }

        let id = VoiceId(self.next_id);
        self.next_id += 1;
        voice.id = id;
        self.virtual_voices.push(voice);
        Some(id)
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
mod tests {
    use super::*;
    use crate::spatial::attenuation::AttenuationModel;
    use crate::BusId;
    use glam::Vec3;

    fn make_voice_at(position: Vec3, priority: u8) -> VirtualVoice {
        VirtualVoice {
            id: VoiceId(0), // will be overwritten by allocate
            position,
            velocity: Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            priority,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: AttenuationModel::InverseSquared,
            state: VoiceState::Playing,
            bus: BusId(1),
            playback_position: 0,
        }
    }

    #[test]
    fn allocate_returns_unique_ids() {
        let mut pool = VoicePool::new(4);
        let id1 = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
        let id2 = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
        assert_ne!(id1, id2);
    }

    #[test]
    fn free_removes_voice() {
        let mut pool = VoicePool::new(4);
        let id = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
        assert_eq!(pool.virtual_count(), 1);
        pool.free(id);
        assert_eq!(pool.virtual_count(), 0);
    }

    #[test]
    fn update_physical_fills_slots() {
        let mut pool = VoicePool::new(4);
        for i in 0..4 {
            pool.allocate(make_voice_at(Vec3::new(i as f32, 0.0, 0.0), 128))
                .unwrap();
        }
        let listener = ListenerState::default();
        pool.update_physical(&listener);
        assert_eq!(pool.physical_count(), 4);
    }

    #[test]
    fn voice_stealing_when_full() {
        let mut pool = VoicePool::new(2);
        // Add 4 voices at increasing distances (closer = higher score)
        pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
            .unwrap(); // closest
        pool.allocate(make_voice_at(Vec3::new(5.0, 0.0, 0.0), 128))
            .unwrap();
        pool.allocate(make_voice_at(Vec3::new(20.0, 0.0, 0.0), 128))
            .unwrap();
        pool.allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 128))
            .unwrap(); // furthest

        let listener = ListenerState::default();
        pool.update_physical(&listener);

        assert_eq!(pool.physical_count(), 2);
        // The two furthest voices should be virtualized
        let virtualized: Vec<_> = pool
            .virtual_voices
            .iter()
            .filter(|v| v.state == VoiceState::Virtualized)
            .collect();
        assert_eq!(virtualized.len(), 2);
    }

    #[test]
    fn high_priority_beats_distance() {
        let mut pool = VoicePool::new(1);
        // Far but high priority
        pool.allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 255))
            .unwrap();
        // Close but low priority
        pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 0))
            .unwrap();

        let listener = ListenerState::default();
        pool.update_physical(&listener);

        assert_eq!(pool.physical_count(), 1);
        // The physical slot should have the high-priority voice
        let physical_id = pool.physical_slots[0];
        let physical_voice = pool
            .virtual_voices
            .iter()
            .find(|v| v.id == physical_id)
            .unwrap();
        assert_eq!(physical_voice.priority, 255);
    }

    #[test]
    fn nan_score_does_not_panic() {
        let mut pool = VoicePool::new(2);
        // Normal voice
        pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
            .unwrap();
        // Voice with NaN position -- will produce NaN score
        pool.allocate(make_voice_at(Vec3::new(f32::NAN, 0.0, 0.0), 128))
            .unwrap();
        // Another normal voice
        pool.allocate(make_voice_at(Vec3::new(2.0, 0.0, 0.0), 128))
            .unwrap();

        let listener = ListenerState::default();
        pool.update_physical(&listener);

        // Should not panic and NaN-scored voice should sort last (not physical)
        assert_eq!(pool.physical_count(), 2);
        // The two physical voices should be the non-NaN ones
        for &slot_id in pool.active_physical() {
            let voice = pool
                .virtual_voices
                .iter()
                .find(|v| v.id == slot_id)
                .unwrap();
            assert!(
                !voice.position.x.is_nan(),
                "NaN-scored voice should not be physical"
            );
        }
    }

    #[test]
    fn max_virtual_voices_cap_enforced() {
        let mut pool = VoicePool::new(4);
        pool.max_virtual_voices = 4;

        // Fill the pool to capacity
        for i in 0..4 {
            pool.allocate(make_voice_at(Vec3::new(i as f32, 0.0, 0.0), 128))
                .unwrap();
        }
        assert_eq!(pool.virtual_count(), 4);

        // Allocating one more with higher priority should evict one
        pool.allocate(make_voice_at(Vec3::new(100.0, 0.0, 0.0), 200))
            .unwrap();
        assert_eq!(pool.virtual_count(), 4); // Still at cap, not over
    }

    #[test]
    fn max_virtual_voices_rejects_lower_priority() {
        let mut pool = VoicePool::new(4);
        pool.max_virtual_voices = 2;

        pool.allocate(make_voice_at(Vec3::ZERO, 100)).unwrap();
        pool.allocate(make_voice_at(Vec3::ZERO, 200)).unwrap();
        assert_eq!(pool.virtual_count(), 2);

        // Incoming voice with priority <= min existing (100) should be rejected
        let result = pool.allocate(make_voice_at(Vec3::ZERO, 50));
        assert!(result.is_none(), "lower priority voice should be rejected");
        assert_eq!(pool.virtual_count(), 2);

        // Equal priority should also be rejected
        let result = pool.allocate(make_voice_at(Vec3::ZERO, 100));
        assert!(result.is_none(), "equal priority voice should be rejected");
        assert_eq!(pool.virtual_count(), 2);
    }

    #[test]
    fn max_virtual_voices_evicts_lowest_priority() {
        let mut pool = VoicePool::new(4);
        pool.max_virtual_voices = 3;

        pool.allocate(make_voice_at(Vec3::ZERO, 100)).unwrap();
        pool.allocate(make_voice_at(Vec3::ZERO, 50)).unwrap(); // lowest priority
        pool.allocate(make_voice_at(Vec3::ZERO, 200)).unwrap();

        assert_eq!(pool.virtual_count(), 3);

        // This allocation should evict the priority-50 voice
        let new_id = pool.allocate(make_voice_at(Vec3::ZERO, 150)).unwrap();
        assert_eq!(pool.virtual_count(), 3);

        // The new voice should be present
        assert!(pool.virtual_voices.iter().any(|v| v.id == new_id));

        // No voice with priority 50 should remain
        assert!(!pool.virtual_voices.iter().any(|v| v.priority == 50));
    }

    #[test]
    fn default_max_virtual_voices_is_512() {
        let pool = VoicePool::new(32);
        assert_eq!(pool.max_virtual_voices, 512);
    }

    #[test]
    fn virtualized_voice_promoted_on_update() {
        let mut pool = VoicePool::new(1);
        let id1 = pool
            .allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 128))
            .unwrap();
        let id2 = pool
            .allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
            .unwrap();

        let listener = ListenerState::default();
        pool.update_physical(&listener);

        // id2 should be physical (closer), id1 virtualized
        assert!(pool.physical_slots.contains(&id2));
        let v1 = pool.virtual_voices.iter().find(|v| v.id == id1).unwrap();
        assert_eq!(v1.state, VoiceState::Virtualized);

        // Now free id2 and update -- id1 should be promoted
        pool.free(id2);
        pool.update_physical(&listener);
        assert_eq!(pool.physical_count(), 1);
        assert!(pool.physical_slots.contains(&id1));
        let v1 = pool.virtual_voices.iter().find(|v| v.id == id1).unwrap();
        assert_eq!(v1.state, VoiceState::Playing);
    }
}
