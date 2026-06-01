use std::collections::HashMap;

use acacia_core::Entity;
use crossbeam_channel::Sender;

use crate::command::AudioCommand;
use crate::voice::pool::VoicePool;
use crate::VoiceId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioSourceDomain {
    Source3D,
    Source2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioSourceKey {
    pub entity: Entity,
    pub domain: AudioSourceDomain,
}

pub struct AudioState {
    pub command_tx: Sender<AudioCommand>,
    pub voice_pool: VoicePool,
    /// Maps source components with active voices to their playing voice IDs.
    /// Used by cleanup to stop voices when entities despawn or sources are removed.
    pub tracked_audio_sources: HashMap<AudioSourceKey, Vec<VoiceId>>,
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
            tracked_audio_sources: HashMap::new(),
        };
        assert_eq!(state.voice_pool.virtual_count(), 0);
        assert!(state.tracked_audio_sources.is_empty());
    }
}
