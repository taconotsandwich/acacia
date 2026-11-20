use super::super::*;
use crate::command::SpatialCommand;

impl MixerEngine {
    pub(in super::super) fn apply_spatial_lane(&mut self, command: SpatialCommand) {
        match command {
            SpatialCommand::SetVoicePaths { voice_id, paths } => {
                if paths.validate().is_err() {
                    return;
                }
                if let Some(voice) = self.voice_mut(&voice_id) {
                    voice.paths = paths;
                }
            }
        }
    }
}
