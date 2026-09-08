use super::AudioState;
use crate::{AudioCommand, AudioError, DirectionalCone, OcclusionParams, VoiceId, VoiceState};

impl AudioState {
    pub fn set_cone(
        &self,
        voice_id: VoiceId,
        cone: Option<DirectionalCone>,
    ) -> Result<(), AudioError> {
        cone.map_or(Ok(()), DirectionalCone::validate)?;
        self.send_spatial_control(voice_id, AudioCommand::SetVoiceCone { voice_id, cone })
    }

    pub fn set_occlusion(
        &self,
        voice_id: VoiceId,
        occlusion: OcclusionParams,
    ) -> Result<(), AudioError> {
        occlusion.validate()?;
        self.send_spatial_control(
            voice_id,
            AudioCommand::SetVoiceOcclusion {
                voice_id,
                occlusion,
            },
        )
    }

    fn send_spatial_control(
        &self,
        voice_id: VoiceId,
        command: AudioCommand,
    ) -> Result<(), AudioError> {
        if self.voice_state(voice_id) == VoiceState::Inactive {
            return Err(AudioError::NoVoiceSlot);
        }
        self.try_send(command)
            .map_err(|_| AudioError::CommandQueueFull)
    }
}
