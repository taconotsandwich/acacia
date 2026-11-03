use serde::{Deserialize, Serialize};

use crate::{AudioEvents, AudioMixer, AudioOwnerInspection, AudioState, BeatClock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncInspection {
    pub owner_budget: usize,
    pub owners: Vec<AudioOwnerInspection>,
}

pub(super) fn capture(
    _audio: &AudioState,
    _mixer: &AudioMixer,
    events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<SyncInspection> {
    let events = events?;
    let owners = events.audio_owner_inspection();
    if owners.is_empty() {
        return None;
    }
    Some(SyncInspection {
        owner_budget: events.audio_owner_budget(),
        owners,
    })
}
