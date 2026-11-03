use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, DialogueEvent, EventInstance, gate};

impl AudioEvents {
    pub(super) fn update_dialogue(
        &mut self,
        _id: AudioEventId,
        _instance: &mut EventInstance,
        _tick: &mut EventTick<'_>,
        _dialogue: &DialogueEvent,
    ) -> Result<(), AudioError> {
        Err(gate::delivery::dialogue())
    }
}
