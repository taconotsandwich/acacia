use super::EventTick;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_device::event::music_switch::MusicSwitchContainer;
use acacia_audio_mixer::event::AudioEventId;

impl AudioEvents {
    pub(super) fn update_music_switch(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        music_switch: &MusicSwitchContainer,
    ) -> Result<(), AudioError> {
        self.tick_music_switch(id, instance, tick, music_switch)
    }
}
