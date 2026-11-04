use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, EventLayer, EventState};

impl AudioEvents {
    pub(super) fn update_layered(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        layers: &[EventLayer],
    ) -> Result<(), AudioError> {
        if instance.state == EventState::Stopping {
            self.stop_independent_children(instance)?;
        }
        let Some(controls) = self.control_voices(id, instance, tick, 1)? else {
            return Ok(());
        };
        self.prepare_voice_transition(instance, tick, &controls)?;
        self.start_layers(
            id,
            instance,
            layers,
            tick,
            controls.volume,
            controls.playback_rate,
        )?;
        self.project_layer_children(instance, layers, controls.volume, controls.playback_rate);
        if instance.spawned != 0 && instance.is_idle() && instance.nested.children.is_empty() {
            self.finish_parent(id, instance);
        }
        Ok(())
    }
}
