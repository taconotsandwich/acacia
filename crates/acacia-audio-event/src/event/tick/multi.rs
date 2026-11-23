use std::collections::BTreeMap;

use super::EventTick;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_device::SelectionMode;
use acacia_audio_mixer::event::AudioEventId;

impl AudioEvents {
    /// Clips come before events in selection order. A selected event plays as
    /// this event's child for the rest of the start.
    pub(super) fn update_multi(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        clips: &[String],
        selection: SelectionMode,
        events: &[String],
    ) -> Result<(), AudioError> {
        if instance.nested.selection.wanted.is_none() {
            self.update_one_voice(id, instance, tick, |this, instance, tick| {
                if instance.pending_clip.is_none() {
                    let count = clips.len() + events.len();
                    let state = this.selections.prepare(
                        &instance.definition.name,
                        selection,
                        count,
                        &this.memory,
                    )?;
                    let entry = state.choose(selection, count, &mut this.random);
                    let Some(path) = clips.get(entry) else {
                        instance.nested.selection.wanted = Some(entry - clips.len());
                        return Ok(None);
                    };
                    instance.pending_clip = Some((tick.resolve_clip)(path)?);
                }
                instance.loaded_pending_clip()
            })?;
        }
        match instance.nested.selection.wanted {
            Some(entry) => self.update_nested(id, instance, tick, &events[entry], &BTreeMap::new()),
            None => Ok(()),
        }
    }
}
