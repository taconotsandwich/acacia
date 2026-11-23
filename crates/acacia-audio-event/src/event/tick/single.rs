use super::EventTick;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::AudioEventId;

impl AudioEvents {
    pub(super) fn update_single(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        clip: &str,
    ) -> Result<(), AudioError> {
        self.update_one_voice(id, instance, tick, |_, instance, tick| {
            if instance.pending_clip.is_none() {
                instance.pending_clip = Some((tick.resolve_clip)(clip)?);
            }
            instance.loaded_pending_clip()
        })
    }
}
