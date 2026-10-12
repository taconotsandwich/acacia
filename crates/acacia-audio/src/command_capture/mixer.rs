use super::bus_graph::{BorrowedBusGraph, RecordedBusGraph};
use crate::reverb_zone::{MAX_REVERB_BUSES, MAX_REVERB_ZONES, PreparedReverbZones};
use crate::{
    AudioCommand, AudioError, BusId, ReverbZone, mixer::compensation::CompensationPreparation,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedReverbZones<Z = Vec<ReverbZone>> {
    pub zones: Z,
    pub buses: [Option<BusId>; MAX_REVERB_BUSES],
    pub fades: [f32; MAX_REVERB_BUSES],
}

impl RecordedReverbZones {
    fn validate(&self) -> Result<(), AudioError> {
        if self.zones.len() > MAX_REVERB_ZONES
            || self
                .zones
                .windows(2)
                .any(|pair| pair[0].priority < pair[1].priority)
            || self
                .fades
                .iter()
                .any(|fade| !fade.is_finite() || !(0.0..=60.0).contains(fade))
            || self
                .buses
                .iter()
                .enumerate()
                .any(|(index, bus)| bus.is_some() && self.buses[..index].contains(bus))
        {
            return Err(super::replay::invalid(
                "invalid recorded reverb zone routing",
            ));
        }
        for zone in &self.zones {
            zone.validate()?;
            if !self.buses.contains(&Some(zone.bus)) {
                return Err(super::replay::invalid(
                    "reverb zone has no recorded return slot",
                ));
            }
        }
        Ok(())
    }
}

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
                zones: RecordedReverbZones {
                    zones: &zones.zones,
                    buses: zones.buses,
                    fades: zones.fades,
                },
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
            Self::SetReverbZones { zones } => zones.validate(),
        }
    }

    pub(crate) fn prepare(
        self,
        analyzers: &mut super::analyzers::AnalyzerReplayRegistry,
        schedule: &mut crate::clock::deadline::ReplaySchedule,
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
                AudioCommand::SetReverbZones(Box::new(PreparedReverbZones {
                    zones: zones.zones,
                    buses: zones.buses,
                    fades: zones.fades,
                }))
            }
        })
    }
}
