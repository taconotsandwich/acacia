use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, SwitchContainer, gate};

impl AudioEvents {
    pub(super) fn update_switch(
        &mut self,
        _id: AudioEventId,
        _instance: &mut EventInstance,
        _tick: &mut EventTick<'_>,
        _switch: &SwitchContainer,
    ) -> Result<(), AudioError> {
        Err(gate::container::switch())
    }
}
