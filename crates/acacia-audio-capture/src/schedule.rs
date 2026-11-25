use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeShape;
use acacia_audio_clock::clock::deadline::{
    DeadlineUpdate, RecordedDeadlineUpdate, RecordedScheduledTime, ReplaySchedule,
};
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_mixer::AudioCommand;
use acacia_audio_mixer::mixer::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSnapshotRamp {
    pub from_weight: f32,
    pub to_weight: f32,
    pub start_at: RecordedScheduledTime,
    pub duration_samples: u64,
    pub shape: FadeShape,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSnapshotLayer {
    pub volume_db: f32,
    pub ramps: Vec<RecordedSnapshotRamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSnapshotMix {
    pub layers: Vec<RecordedSnapshotLayer>,
    pub enabled: bool,
}

impl RecordedSnapshotMix {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            if self.layers.len() > 1_000_000 {
                return Err(super::replay::invalid("too many snapshot layers"));
            }
            for layer in &self.layers {
                if !layer.volume_db.is_finite() || layer.ramps.len() > 1_000_000 {
                    return Err(super::replay::invalid("invalid recorded snapshot layer"));
                }
                for ramp in &layer.ramps {
                    if !(0.0..=1.0).contains(&ramp.from_weight)
                        || !(0.0..=1.0).contains(&ramp.to_weight)
                    {
                        return Err(super::replay::invalid("invalid snapshot ramp weight"));
                    }
                    ramp.start_at.validate()?;
                }
            }
            Ok(())
        }
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            schedule: &mut ReplaySchedule,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<SnapshotMix, AudioError> {
            self.validate()?;
            let layers = self.layers.into_iter().map(|layer| {
                SnapshotLayer::new(
                    layer.volume_db,
                    layer.ramps.into_iter().map(|ramp| {
                        Ok(SnapshotRamp {
                            from_weight: ramp.from_weight,
                            to_weight: ramp.to_weight,
                            start_at: schedule.time(ramp.start_at)?,
                            duration_samples: ramp.duration_samples,
                            shape: ramp.shape,
                        })
                    }),
                    memory,
                )
            });
            let mut mix = SnapshotMix::new(layers, memory)?;
            if !self.enabled {
                mix.disable();
            }
            Ok(mix)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedTimedCommand<
    M = RecordedSnapshotMix,
    U = Vec<RecordedDeadlineUpdate>,
    P = acacia_audio_midi::MidiMessage,
> {
    SendMidi {
        voice_id: VoiceId,
        message: P,
        at: RecordedScheduledTime,
    },
    StopVoiceAt {
        voice_id: VoiceId,
        at: RecordedScheduledTime,
        fade: Fade,
    },
    UpdateMusicalDeadlines {
        updates: U,
    },
    SetBusSnapshot {
        bus: BusId,
        mix: M,
    },
}

pub(super) type BorrowedTimed<'a> =
    RecordedTimedCommand<&'a SnapshotMix, &'a DeadlineUpdate, &'a acacia_audio_midi::MidiMessage>;

impl<'a> BorrowedTimed<'a> {
    test_access! {
        pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
            Some(match command {
                AudioCommand::SendMidi { voice_id, packet } => Self::SendMidi {
                    voice_id: *voice_id,
                    message: &packet.message,
                    at: (&packet.at).into(),
                },
                AudioCommand::StopVoiceAt { voice_id, at, fade } => Self::StopVoiceAt {
                    voice_id: *voice_id,
                    at: at.into(),
                    fade: *fade,
                },
                AudioCommand::UpdateMusicalDeadlines(updates) => {
                    Self::UpdateMusicalDeadlines { updates }
                }
                AudioCommand::SetBusSnapshot { bus, mix } => Self::SetBusSnapshot { bus: *bus, mix },
                _ => return None,
            })
        }
    }
}

impl RecordedTimedCommand {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            match self {
                Self::SendMidi { at, .. } => at.validate()?,
                Self::StopVoiceAt { at, fade, .. } => {
                    at.validate()?;
                    if !fade.seconds.is_finite() || fade.seconds < 0.0 {
                        return Err(super::replay::invalid("invalid scheduled fade"));
                    }
                }
                Self::UpdateMusicalDeadlines { updates } => {
                    if updates.len() > 4096 {
                        return Err(super::replay::invalid("too many musical deadline updates"));
                    }
                    for update in updates {
                        update.deadline.validate()?;
                    }
                }
                Self::SetBusSnapshot { mix, .. } => mix.validate()?,
            }
            Ok(())
        }
    }

    test_access! {

        pub(super) fn prepare(
            self,
            schedule: &mut ReplaySchedule,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<AudioCommand, AudioError> {
            self.validate()?;
            Ok(match self {
                Self::SendMidi {
                    voice_id,
                    message,
                    at,
                } => AudioCommand::SendMidi {
                    voice_id,
                    packet: acacia_audio_midi::sampler::queue::Packet::new(
                        message,
                        schedule.time(at)?,
                        memory,
                    )?,
                },
                Self::StopVoiceAt { voice_id, at, fade } => AudioCommand::StopVoiceAt {
                    voice_id,
                    at: schedule.time(at)?,
                    fade,
                },
                Self::UpdateMusicalDeadlines { updates } => {
                    AudioCommand::UpdateMusicalDeadlines(schedule.update(updates)?)
                }
                Self::SetBusSnapshot { bus, mix } => AudioCommand::SetBusSnapshot {
                    bus,
                    mix: mix.prepare(schedule, memory)?,
                },
            })
        }
    }
}

#[cfg(test)]
#[path = "tests/snapshot_memory.rs"]
mod memory_tests;
