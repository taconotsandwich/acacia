use std::sync::Arc;

use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, AudioNotice, EventInstance};

impl AudioEvents {
    pub(super) fn update_programmer(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let sample = tick.beat.clock_sample();
        self.update_one_voice(id, instance, tick, |events, instance, _| {
            if let Some(clip) = &instance.programmer_clip {
                return Ok(Some(Arc::new(clip.clone())));
            }
            if !instance.programmer_requested {
                events.notices.push(AudioNotice::ProgrammerRequest {
                    event: id,
                    dsp_sample: sample,
                });
                instance.programmer_requested = true;
            }
            Ok(None)
        })
    }
}
