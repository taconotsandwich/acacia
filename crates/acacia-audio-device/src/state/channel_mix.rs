use super::AudioState;
use acacia_audio_core::{AudioChannelMixMatrix, AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_voice::voice::source::AudioPlaybackState;

impl AudioState {
    pub(crate) fn default_mix_matrix(
        &self,
        input: &acacia_audio_core::AudioSpeakerLayout,
    ) -> Result<acacia_audio_core::PreparedMixMatrix, AudioError> {
        let output = self
            .mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2));
        acacia_audio_core::PreparedMixMatrix::for_layouts(input, &output, &self.memory())
    }

    pub(crate) fn validate_mix_matrix(
        &self,
        channels: u16,
        matrix: Option<&AudioChannelMixMatrix>,
    ) -> Result<(), AudioError> {
        let Some(matrix) = matrix else {
            return Ok(());
        };
        let output = self.mix_format().map_or_else(
            || self.runtime_config.resolved_mix_layout(2).channels() as u16,
            |format| format.channels,
        );
        if matrix.input_channels() != usize::from(channels) || matrix.output_channels() != usize::from(output) {
            return Err(acacia_audio_core::channels::invalid(
                "voice matrix must match its source channels and the fixed mixer output channels",
            ));
        }
        Ok(())
    }

    pub fn voice_mix_matrix(&self, voice: AudioVoiceId) -> Result<Option<&AudioChannelMixMatrix>, AudioError> {
        if self.voice_state(voice) == AudioPlaybackState::Inactive {
            return Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not playing",
            });
        }
        Ok(self.tracked(voice)?.mix_matrix.as_deref())
    }

    /// Apply a matrix before inserts and spatialization. Stereo pan balances
    /// the matrix output, with unity gain at center. None restores default mixing.
    pub fn set_voice_mix_matrix(
        &mut self,
        voice_id: AudioVoiceId,
        matrix: Option<&AudioChannelMixMatrix>,
    ) -> Result<(), AudioError> {
        self.voice_mix_matrix(voice_id)?;
        if self.tracked(voice_id)?.ambisonic.is_some() {
            return Err(acacia_audio_core::channels::invalid(
                "ambisonic voices own their channel decoding",
            ));
        }
        self.validate_mix_matrix(self.tracked(voice_id)?.mix_channels, matrix)?;
        let matrix = matrix
            .map(|matrix| acacia_audio_core::PreparedMixMatrix::copy(matrix, &self.memory()))
            .transpose()?;
        self.send_control(AudioCommand::SetVoiceMixMatrix {
            voice_id,
            matrix: matrix.clone(),
        })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("validated voice")
            .mix_matrix = matrix;
        Ok(())
    }
}
