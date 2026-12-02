use super::bus_graph::{BorrowedBusGraph, RecordedBusGraph};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::mixer::compensation::CompensationPreparation;
use acacia_audio_spatial::RecordedAudioReverbZones;
use serde::{Deserialize, Serialize};

use acacia_audio_spatial::{PreparedAudioReverbZonesInternal, RecordedAudioReverbZonesInternal};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedMixerCommand<G = Box<RecordedBusGraph>, Z = RecordedAudioReverbZones> {
    SetBusGraph {
        graph: G,
    },
    SetLatencyCompensation {
        compensation: Option<CompensationPreparation>,
    },
    SetReverbSends {
        sends: Z,
    },
}

pub(super) type BorrowedMixer<'a> = RecordedMixerCommand<BorrowedBusGraph<'a>, &'a RecordedAudioReverbZones>;

impl<'a> BorrowedMixer<'a> {
    pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
        Some(match command {
            AudioCommand::SetBusGraph { graph } => Self::SetBusGraph {
                graph: BorrowedBusGraph::capture(graph)?,
            },
            AudioCommand::SetLatencyCompensation { compensation } => Self::SetLatencyCompensation {
                compensation: match compensation {
                    Some(value) => Some(value.recording_preparation()?),
                    None => None,
                },
            },
            AudioCommand::SetReverbSends(sends) => Self::SetReverbSends {
                sends: sends.recorded(),
            },
            _ => return None,
        })
    }
}

impl RecordedMixerCommand {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        match self {
            Self::SetBusGraph { graph } => graph.validate(),
            Self::SetLatencyCompensation { compensation } => {
                compensation.map_or(Ok(()), CompensationPreparation::validate)
            }
            Self::SetReverbSends { sends } => sends.validate(),
        }
    }

    pub(crate) fn prepare(
        self,
        analyzers: &mut super::analyzers::AnalyzerReplayRegistry,
        schedule: &mut acacia_audio_clock::clock::deadline::ReplaySchedule,
    ) -> Result<AudioCommand, AudioError> {
        self.validate()?;
        Ok(match self {
            Self::SetBusGraph { graph } => AudioCommand::SetBusGraph {
                graph: graph.prepare(analyzers, schedule)?,
            },
            Self::SetLatencyCompensation { compensation } => AudioCommand::SetLatencyCompensation {
                compensation: compensation
                    .map(|preparation| preparation.build(analyzers.memory()))
                    .transpose()?,
            },
            Self::SetReverbSends { sends } => AudioCommand::SetReverbSends(Box::new(sends.into_prepared_snapshot()?)),
        })
    }
}
