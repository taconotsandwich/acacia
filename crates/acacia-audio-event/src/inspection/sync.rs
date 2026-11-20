use serde::{Deserialize, Serialize};

use crate::{
    AudioBusBindingInspection, AudioBusMeterInspection, AudioEvents, AudioMixer,
    AudioOwnerInspection, AudioState, AudioStateGroupInspection, BeatClock,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncInspection {
    pub owner_budget: usize,
    pub owners: Vec<AudioOwnerInspection>,
    pub state_groups: Vec<AudioStateGroupInspection>,
    pub bus_bindings: Vec<AudioBusBindingInspection>,
    pub bus_meters: Vec<AudioBusMeterInspection>,
}

pub(super) fn capture(
    _audio: &AudioState,
    _mixer: &AudioMixer,
    events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<SyncInspection> {
    let events = events?;
    let owners = events.audio_owner_inspection();
    let state_groups = events.audio_state_group_inspection();
    let bus_bindings = events.audio_bus_binding_inspection();
    let bus_meters = events.audio_bus_meter_inspection();
    if owners.is_empty()
        && state_groups.is_empty()
        && bus_bindings.is_empty()
        && bus_meters.is_empty()
    {
        return None;
    }
    Some(SyncInspection {
        owner_budget: events.audio_owner_budget(),
        owners,
        state_groups,
        bus_bindings,
        bus_meters,
    })
}
