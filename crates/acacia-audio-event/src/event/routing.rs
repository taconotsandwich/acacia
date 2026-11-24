use super::AudioEvents;
use acacia_audio_clock::SendTap;
use acacia_audio_core::{AudioError, BusId};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::routing::VoiceSend;
use acacia_audio_mixer::voice::routing::{MAX_VOICE_SENDS, update_send};

impl AudioEvents {
    /// Set a route for current and future voices. Changes survive stop/start;
    /// queue pressure is retried per voice without restarting modulation.
    /// Bus existence is checked when the event updates its voices.
    pub fn set_send(
        &mut self,
        event: AudioEventId,
        target: BusId,
        level: f32,
        tap: SendTap,
    ) -> Result<(), AudioError> {
        let instance = self.voice_instance_mut(event)?;
        update_send(
            &mut instance.sends,
            VoiceSend {
                bus: target,
                level,
                tap,
            },
        )
    }

    pub fn send_level(
        &self,
        event: AudioEventId,
        target: BusId,
        tap: SendTap,
    ) -> Result<f32, AudioError> {
        let instance = self
            .instance(event)
            .filter(|instance| !instance.is_released())
            .ok_or_else(|| {
                acacia_audio_device::event::parameter_value::invalid("unknown or released event")
            })?;
        Ok(instance
            .sends
            .iter()
            .flatten()
            .find(|send| send.bus == target && send.tap == tap)
            .map_or(0.0, |send| send.level))
    }

    pub fn remove_send(
        &mut self,
        event: AudioEventId,
        target: BusId,
        tap: SendTap,
    ) -> Result<(), AudioError> {
        self.set_send(event, target, 0.0, tap)
    }
}

pub(super) fn sync_sends(
    voice: &mut super::instance::EventVoice,
    desired: &[Option<VoiceSend>; MAX_VOICE_SENDS],
    audio: &mut AudioState,
) -> Result<(), AudioError> {
    // Remove obsolete routes before adding replacements to a full voice.
    // Change the accepted cache only after each command enters the queue.
    for current in &mut voice.sends {
        if let Some(send) = *current
            && !desired
                .iter()
                .flatten()
                .any(|next| next.bus == send.bus && next.tap == send.tap)
        {
            audio.remove_send(voice.id, send.bus, send.tap)?;
            *current = None;
        }
    }
    for &send in desired.iter().flatten() {
        if !voice.sends.contains(&Some(send)) {
            audio.set_send(voice.id, send.bus, send.level, send.tap)?;
            update_send(&mut voice.sends, send).expect("accepted send fits the voice cache");
        }
    }
    Ok(())
}
