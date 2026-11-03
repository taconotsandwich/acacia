use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, MusicSwitchContainer, gate};

impl AudioEvents {
    pub(super) fn update_music_switch(
        &mut self,
        _id: AudioEventId,
        _instance: &mut EventInstance,
        _tick: &mut EventTick<'_>,
        _music_switch: &MusicSwitchContainer,
    ) -> Result<(), AudioError> {
        Err(gate::music::music_switch())
    }
}
