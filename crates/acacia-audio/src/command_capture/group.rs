use super::RecordedPlayback;
use super::source::BorrowedPlayback;
use crate::clock::deadline::ReplaySchedule;
use crate::{AudioCommand, AudioError, SpeakerLayout};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub use crate::voice::group::RecordedGroupGate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceGroup<P = RecordedPlayback> {
    pub voices: Vec<P>,
    pub gate: RecordedGroupGate,
}

pub(super) type BorrowedGroup<'a> = RecordedVoiceGroup<BorrowedPlayback<'a>>;

impl<'a> BorrowedGroup<'a> {
    pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
        let AudioCommand::PlayGroup(group) = command else {
            return None;
        };
        if group.commands.is_empty() || group.commands.len() > crate::command::MAX_GROUP_VOICES {
            return None;
        }
        let voices = group
            .commands
            .iter()
            .map(|command| BorrowedPlayback::capture(command.as_ref()?))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            voices,
            gate: group.start.recorded(),
        })
    }
}

impl RecordedVoiceGroup {
    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        if self.voices.is_empty() || self.voices.len() > crate::command::MAX_GROUP_VOICES {
            return Err(super::replay::invalid("invalid recorded voice group size"));
        }
        // Check the gate without allocating producers or touching mixer state.
        crate::voice::group::GroupStart::replay(self.gate)?;
        for voice in &self.voices {
            voice.validate(rate)?;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        layout: &SpeakerLayout,
        rate: u32,
        schedule: &mut ReplaySchedule,
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        let commands = self
            .voices
            .into_iter()
            .map(|voice| voice.prepare(layout, rate, schedule).map(Some))
            .collect::<Result<Box<[_]>, _>>()?;
        Ok(AudioCommand::PlayGroup(crate::command::VoiceGroup {
            commands,
            start: Arc::new(crate::voice::group::GroupStart::replay(self.gate)?),
        }))
    }
}
