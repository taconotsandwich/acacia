use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::{channels::soundfield::PreparedAmbisonic, command::AudioCommand};
use acacia_audio_spatial::AmbisonicOptions;
use acacia_audio_voice::voice::source::VoiceState;

impl AudioState {
    pub(crate) fn prepare_ambisonic(
        &self,
        options: Option<AmbisonicOptions>,
        channels: u16,
    ) -> Result<Option<Box<PreparedAmbisonic>>, AudioError> {
        let Some(options) = options else {
            return Ok(None);
        };
        if channels != 4 {
            return Err(acacia_audio_core::channels::invalid(
                "ambisonic playback requires four source channels",
            ));
        }
        let output = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        Ok(Some(PreparedAmbisonic::new(
            options,
            &output,
            &self.memory(),
        )?))
    }

    pub fn voice_ambisonic_options(
        &self,
        voice: VoiceId,
    ) -> Result<Option<AmbisonicOptions>, AudioError> {
        if self.voice_state(voice) == VoiceState::Inactive {
            return Err(acacia_audio_core::channels::invalid("voice is not playing"));
        }
        Ok(self.tracked(voice)?.ambisonic.as_ref().map(|options| {
            *options
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }))
    }

    /// Rotate a playing soundfield. World playback uses an offset from the
    /// attached entity, or world axes when detached. Listener-relative playback
    /// uses default-listener axes and ignores the entity's orientation.
    pub fn set_ambisonic_rotation(
        &self,
        voice: VoiceId,
        rotation: glam::Quat,
    ) -> Result<(), AudioError> {
        let rotation = acacia_audio_core::channels::ambisonics::normalize_rotation(rotation)?;
        if self.voice_state(voice) == VoiceState::Inactive {
            return Err(acacia_audio_core::channels::invalid("voice is not playing"));
        }
        let options = self
            .tracked(voice)?
            .ambisonic
            .as_ref()
            .ok_or_else(|| acacia_audio_core::channels::invalid("voice is not ambisonic"))?;
        // This shadow is control-side only; the mixer receives a value command.
        let mut options = options
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.send_control(AudioCommand::SetAmbisonicRotation {
            voice_id: voice,
            rotation,
        })?;
        options.rotation = rotation;
        Ok(())
    }
}
