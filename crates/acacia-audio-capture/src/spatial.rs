use serde::{Deserialize, Serialize};

use super::super::graph_replay::ReplayContext;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::command::SpatialCommand;
use acacia_audio_spatial::spatial::paths::VoicePaths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Recorded {
    SetVoicePaths {
        voice_id: VoiceId,
        paths: VoicePaths,
    },
}
test_access! {

pub(super) type Borrowed<'a> = Recorded;
}

test_access! {

pub(super) fn capture(command: &SpatialCommand) -> Option<Borrowed<'_>> {
    match command {
        SpatialCommand::SetVoicePaths { voice_id, paths } => Some(Recorded::SetVoicePaths {
            voice_id: *voice_id,
            paths: *paths,
        }),
    }
}
}

pub(super) fn kind(command: &SpatialCommand) -> &'static str {
    match command {
        SpatialCommand::SetVoicePaths { .. } => "set_voice_paths",
    }
}

impl Recorded {
    pub(super) fn prepare(
        self,
        _layout: &acacia_audio_core::SpeakerLayout,
        _rate: u32,
        _context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        match self {
            Self::SetVoicePaths { voice_id, paths } => {
                paths.validate()?;
                Ok(AudioCommand::Spatial(SpatialCommand::SetVoicePaths {
                    voice_id,
                    paths,
                }))
            }
        }
    }
}
