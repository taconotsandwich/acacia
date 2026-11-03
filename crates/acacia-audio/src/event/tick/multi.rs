use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, SelectionMode};

impl AudioEvents {
    pub(super) fn update_multi(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        clips: &[String],
        selection: SelectionMode,
    ) -> Result<(), AudioError> {
        self.update_one_voice(id, instance, tick, |events, instance, tick| {
            if instance.pending_clip.is_none() {
                let state = events.selections.prepare(
                    &instance.definition.name,
                    selection,
                    clips.len(),
                    &events.memory,
                )?;
                let path = &clips[state.choose(selection, clips.len(), &mut events.random)];
                instance.pending_clip = Some((tick.resolve_clip)(path)?);
            }
            instance.loaded_pending_clip()
        })
    }
}
