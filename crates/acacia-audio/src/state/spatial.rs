use super::AudioState;
use crate::{AudioCommand, AudioError, DirectionalCone, OcclusionParams, VoiceId, VoiceState};

impl AudioState {
    pub fn set_cone(
        &self,
        voice_id: VoiceId,
        cone: Option<DirectionalCone>,
    ) -> Result<(), AudioError> {
        validate_cone(cone)?;
        self.send_spatial_control(voice_id, AudioCommand::SetVoiceCone { voice_id, cone })
    }

    pub fn set_occlusion(
        &self,
        voice_id: VoiceId,
        occlusion: OcclusionParams,
    ) -> Result<(), AudioError> {
        validate_occlusion(occlusion)?;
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

pub(super) fn validate_cone(cone: Option<DirectionalCone>) -> Result<(), AudioError> {
    let Some(cone) = cone else { return Ok(()) };
    if !cone.forward.is_finite()
        || !cone.forward.length_squared().is_finite()
        || cone.forward.length_squared() == 0.0
        || !cone.inner_angle.is_finite()
        || !cone.outer_angle.is_finite()
        || !(0.0..=360.0).contains(&cone.inner_angle)
        || !(cone.inner_angle..=360.0).contains(&cone.outer_angle)
        || !cone.outer_gain.is_finite()
        || !(0.0..=1.0).contains(&cone.outer_gain)
    {
        return Err(AudioError::InvalidParameter {
            name: "cone",
            reason: "requires a finite nonzero forward, 0 <= inner <= outer <= 360 degrees and gain in 0..=1",
        });
    }
    Ok(())
}

pub(super) fn validate_occlusion(params: OcclusionParams) -> Result<(), AudioError> {
    if [params.occlusion, params.obstruction]
        .into_iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
    {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name: "occlusion",
            reason: "occlusion and obstruction must be finite and in 0..=1",
        })
    }
}
