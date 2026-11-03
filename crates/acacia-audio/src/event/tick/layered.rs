use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, EventLayer};

impl AudioEvents {
    pub(super) fn update_layered(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        layers: &[EventLayer],
    ) -> Result<(), AudioError> {
        let Some(controls) = self.control_voices(id, instance, tick, 1)? else {
            return Ok(());
        };
        self.prepare_voice_transition(instance, tick, &controls)?;
        self.start_layers(
            instance,
            layers,
            tick,
            controls.volume,
            controls.playback_rate,
        )?;
        if instance.spawned != 0 && instance.is_idle() {
            self.finish_instance(id, instance);
        }
        Ok(())
    }
}
