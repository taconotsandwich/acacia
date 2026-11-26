use super::AudioState;
use acacia_audio_clock::Fade;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::command::AudioCommand;

impl AudioState {
    /// Ramp buffered/encoded clip transport from its current speed to 0..=1.
    /// Zero holds the source cursor; one restores normal transport. This
    /// multiplies playback rate and source amplitude independently of voice controls.
    /// Pause and scheduled starts hold the ramp; source effects can ring out.
    pub fn set_tape_speed(
        &mut self,
        voice_id: VoiceId,
        speed: f32,
        ramp: Fade,
    ) -> Result<(), AudioError> {
        self.tape_speed(voice_id)?;
        if !speed.is_finite() || !(0.0..=1.0).contains(&speed) {
            return Err(AudioError::InvalidParameter {
                name: "tape speed",
                reason: "must be finite and in 0..=1",
            });
        }
        ramp.validate()?;
        self.send_control(AudioCommand::SetVoiceTapeSpeed {
            voice_id,
            speed,
            ramp,
        })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("tracked clip voice")
            .tape_speed = speed;
        Ok(())
    }

    /// Last accepted target speed. Generators and externally pushed PCM do not
    /// have a clip transport and reject this operation.
    pub fn tape_speed(&self, voice_id: VoiceId) -> Result<f32, AudioError> {
        let voice = self.tracked(voice_id)?;
        if voice.clip.is_none() {
            return Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "tape transport requires a buffered or encoded clip",
            });
        }
        Ok(voice.tape_speed)
    }
}

#[cfg(test)]
#[path = "../tests/voice/tape.rs"]
pub(crate) mod tests;
