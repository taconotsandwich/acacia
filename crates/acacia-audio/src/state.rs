use std::collections::HashMap;

use acacia_core::Entity;
use crossbeam_channel::Sender;

use crate::command::AudioCommand;
use crate::voice::pool::VoicePool;
use crate::VoiceId;

pub struct AudioState {
    pub command_tx: Sender<AudioCommand>,
    pub voice_pool: VoicePool,
    /// Maps entities with active audio audio_components to their playing voice IDs.
    /// Used by the cleanup system to stop voices when entities are despawned.
    pub tracked_audio_components: HashMap<Entity, Vec<VoiceId>>,
}

impl acacia_ecs::Resource for AudioState {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_state_construction() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let state = AudioState {
            command_tx: tx,
            voice_pool: VoicePool::new(64),
            tracked_audio_components: HashMap::new(),
        };
        assert_eq!(state.voice_pool.virtual_count(), 0);
        assert!(state.tracked_audio_components.is_empty());
    }
}
