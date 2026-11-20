use super::*;

impl MixerEngine {
    pub(super) fn apply_spatial_command(&mut self, command: AudioCommand) {
        match command {
            AudioCommand::SetVoicePosition {
                voice_id,
                position,
                source_rotation,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    rotate_attached_soundfield(voice, source_rotation);
                    let spatial = voice
                        .spatial
                        .get_or_insert_with(PreparedSpatialParams::default);
                    spatial.position = position;
                    spatial.velocity = glam::Vec3::ZERO;
                }
            }
            AudioCommand::SetVoiceCone { voice_id, cone } => {
                if let Some(spatial) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.spatial.as_mut())
                {
                    spatial.cone = cone;
                }
            }
            AudioCommand::SetVoiceOcclusion {
                voice_id,
                occlusion,
            } => {
                if let Some(spatial) = self
                    .voice_mut(&voice_id)
                    .and_then(|voice| voice.spatial.as_mut())
                {
                    spatial.occlusion = occlusion;
                }
            }
            AudioCommand::SetVoiceListenerOcclusion {
                voice_id,
                listener,
                occlusion,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.listener_occlusion[listener] = occlusion;
                }
            }
            AudioCommand::SetVoiceListenerOcclusions {
                voice_id,
                occlusion,
            } => {
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.listener_occlusion = occlusion;
                }
            }
            AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
                let replaced = if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.spatial.replace(spatial)
                } else {
                    self.reclaimer.defer(Reclaim::Spatial(spatial));
                    None
                };
                if let Some(spatial) = replaced {
                    self.reclaimer.defer(Reclaim::Spatial(spatial));
                }
            }
            _ => unreachable!("spatial voice command"),
        }
    }
}
