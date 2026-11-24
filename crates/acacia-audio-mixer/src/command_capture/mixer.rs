use super::bus_graph::RecordedBusGraph;
use crate::AudioCommand;
use crate::mixer::compensation::CompensationPreparation;
use crate::mixer::graph::recorded::BorrowedBusGraph;
use acacia_audio_core::AudioError;
use acacia_audio_spatial::ReverbZone;
use acacia_audio_spatial::reverb_zone::RecordedReverbZones;
use serde::{Deserialize, Serialize};

use acacia_audio_spatial::reverb_zone::{PreparedReverbZonesInternal, RecordedReverbZonesInternal};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedMixerCommand<G = Box<RecordedBusGraph>, Z = RecordedReverbZones> {
    SetBusGraph {
        graph: G,
    },
    SetLatencyCompensation {
        compensation: Option<CompensationPreparation>,
    },
    SetReverbZones {
        zones: Z,
    },
}

pub(super) type BorrowedMixer<'a> =
    RecordedMixerCommand<BorrowedBusGraph<'a>, RecordedReverbZones<&'a [ReverbZone]>>;

impl<'a> BorrowedMixer<'a> {
    test_access! {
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
                AudioCommand::SetReverbZones(zones) => Self::SetReverbZones {
                    zones: zones.recorded(),
                },
                _ => return None,
            })
        }
    }
}

impl RecordedMixerCommand {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            match self {
                Self::SetBusGraph { graph } => graph.validate(),
                Self::SetLatencyCompensation { compensation } => {
                    compensation.map_or(Ok(()), CompensationPreparation::validate)
                }
                Self::SetReverbZones { zones } => zones.validate(),
            }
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
            Self::SetReverbZones { zones } => {
                AudioCommand::SetReverbZones(Box::new(zones.into_prepared()))
            }
        })
    }
}
