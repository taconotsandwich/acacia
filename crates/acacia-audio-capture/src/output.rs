use serde::{Deserialize, Serialize};

use super::super::graph_replay::ReplayContext;
use super::super::spatializers::{BorrowedSpatializers, RecordedSpatializers};
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::command::OutputCommand;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Recorded<S = RecordedSpatializers> {
    SetVoiceSpatializer {
        voice_id: VoiceId,
        spatializer: Option<Box<S>>,
    },
}
test_access! {

pub(super) type Borrowed<'a> = Recorded<BorrowedSpatializers<'a>>;
}

test_access! {

/// A spatializer that cannot save its state has no recipe, as at voice start.
pub(super) fn capture(command: &OutputCommand) -> Option<Borrowed<'_>> {
    match command {
        OutputCommand::SetVoiceSpatializer {
            voice_id,
            spatializer,
        } => Some(Recorded::SetVoiceSpatializer {
            voice_id: *voice_id,
            spatializer: match spatializer {
                Some(prepared) => Some(Box::new(BorrowedSpatializers::capture(prepared)?)),
                None => None,
            },
        }),
    }
}
}

pub(super) fn kind(command: &OutputCommand) -> &'static str {
    match command {
        OutputCommand::SetVoiceSpatializer { .. } => "set_voice_spatializer",
    }
}

impl Recorded {
    pub(super) fn prepare(
        self,
        _layout: &acacia_audio_core::SpeakerLayout,
        _rate: u32,
        context: &mut ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        match self {
            Self::SetVoiceSpatializer {
                voice_id,
                spatializer,
            } => Ok(AudioCommand::Output(OutputCommand::SetVoiceSpatializer {
                voice_id,
                spatializer: spatializer
                    .map(|recorded| recorded.prepare(&context.graphs.memory))
                    .transpose()?,
            })),
        }
    }
}
