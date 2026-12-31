use super::*;
use crate::modal::ModeState;
use acacia_audio_capture_api::BorrowedSampleBits;
use acacia_audio_core::engine::Validate;
use acacia_audio_effects::{AudioEffectProcessor, AudioProcessorSnapshotError};
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use std::io::Write;

pub(super) struct BorrowedNodeSnapshot<'a> {
    source: NodeSnapshotSource<'a>,
    size: usize,
}

enum NodeSnapshotSource<'a> {
    Effect(&'a dyn AudioEffectProcessor),
    Oscillator(&'a acacia_audio_voice::voice::oscillator::Oscillator),
    Granular(&'a acacia_audio_voice::voice::granular::Granulator),
    Clip(&'a dyn super::super::clip::GraphClip),
}

impl<'a> BorrowedNodeSnapshot<'a> {
    fn new(effect: &'a dyn AudioEffectProcessor) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: NodeSnapshotSource::Effect(effect),
            size: effect.snapshot_size()?,
        })
    }

    fn oscillator(
        oscillator: &'a acacia_audio_voice::voice::oscillator::Oscillator,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: NodeSnapshotSource::Oscillator(oscillator),
            size: oscillator.snapshot_size()?,
        })
    }

    fn granular(
        granular: &'a acacia_audio_voice::voice::granular::Granulator,
    ) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: NodeSnapshotSource::Granular(granular),
            size: granular.snapshot_size()?,
        })
    }

    fn graph_clip(clip: &'a dyn super::super::clip::GraphClip) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(Self {
            source: NodeSnapshotSource::Clip(clip),
            size: clip.snapshot_size()?,
        })
    }

    pub(super) fn byte_len(&self) -> usize {
        self.size
    }

    pub(super) fn write(&self, output: &mut dyn Write) -> Result<usize, AudioProcessorSnapshotError> {
        match self.source {
            NodeSnapshotSource::Effect(effect) => effect.write_snapshot(output),
            NodeSnapshotSource::Oscillator(oscillator) => oscillator.write_snapshot(output),
            NodeSnapshotSource::Granular(granular) => granular.write_snapshot(output),
            NodeSnapshotSource::Clip(clip) => clip.write_snapshot(output),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum SavedNode<A = Vec<u32>, M = Vec<ModeState>> {
    Stateless,
    Oscillator {
        options: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions,
        history: usize,
    },
    Granular {
        options: acacia_audio_voice::voice::granular::AudioGranularOptions,
        playing: bool,
        history: usize,
    },
    Effect {
        bypass: bool,
        history: usize,
    },
    Clip(usize),
    Delay(super::super::delay::RecordedHistory<A>),
    OnStart(bool),
    Interval(f64),
    SampleHold(values::SavedSample<A>),
    Wind(crate::wind::WindState),
    Modal {
        ringing: bool,
        modes: M,
    },
}

impl<'a> SavedNode<BorrowedSampleBits<'a>, &'a [ModeState]> {
    fn capture(node: &'a NodeState) -> Result<Self, AudioProcessorSnapshotError> {
        Ok(match node {
            NodeState::Oscillator { source, .. } => Self::Oscillator {
                options: source.options(),
                history: BorrowedNodeSnapshot::oscillator(source)?.byte_len(),
            },
            NodeState::Granular { source, playing } => Self::Granular {
                options: source.options(),
                playing: *playing,
                history: BorrowedNodeSnapshot::granular(source)?.byte_len(),
            },
            NodeState::Effect { effect, bypass, .. } => Self::Effect {
                bypass: *bypass,
                history: BorrowedNodeSnapshot::new(effect.as_ref())?.byte_len(),
            },
            NodeState::Clip { clip, .. } => Self::Clip(BorrowedNodeSnapshot::graph_clip(clip.as_ref())?.byte_len()),
            // Delay history already contains sample bits; its borrowed view
            // serializes those words directly through the node wrapper below.
            NodeState::Delay(_) => return Err(AudioProcessorSnapshotError::Unsupported),
            NodeState::OnStart(value) => Self::OnStart(*value),
            NodeState::Interval { phase, .. } => Self::Interval(*phase),
            NodeState::SampleHold { value, .. } => Self::SampleHold(values::SavedSample::capture(value)),
            NodeState::Wind(wind) => Self::Wind(wind.state()),
            NodeState::Modal(modal) => Self::Modal {
                ringing: modal.ringing(),
                modes: modal.states(),
            },
            _ => Self::Stateless,
        })
    }
}
pub(super) struct Nodes<'a>(pub(super) &'a [Node]);

impl Serialize for Nodes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for node in self.0 {
            if let NodeState::Delay(history) = &node.state {
                let value: SavedNode<&[u32]> = SavedNode::Delay(history.recorded());
                sequence.serialize_element(&value)?;
            } else {
                sequence.serialize_element(&SavedNode::capture(&node.state).map_err(serde::ser::Error::custom)?)?;
            }
        }
        sequence.end()
    }
}

impl SavedNode {
    pub(super) fn restore(self, node: &mut NodeState, bytes: &mut &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        match (self, node) {
            (
                Self::Oscillator { options, history },
                NodeState::Oscillator {
                    source,
                    options: original,
                },
            ) => {
                if !options.frequency.is_finite()
                    || options.frequency < 0.0
                    || options.waveform != original.waveform
                    || options.noise_seed != original.noise_seed
                {
                    return Err(AudioProcessorSnapshotError::InvalidState);
                }
                source.set_options(options);
                source.load_snapshot(take(bytes, history)?)?;
            }
            (
                Self::Granular {
                    options,
                    playing,
                    history,
                },
                NodeState::Granular {
                    source,
                    playing: target,
                },
            ) => {
                let mut expected = source.options();
                expected.grain_pitch = options.grain_pitch;
                expected.grains_per_second = options.grains_per_second;
                if options != expected || options.validate().is_err() {
                    return Err(AudioProcessorSnapshotError::InvalidState);
                }
                source.set_options(options);
                source.load_snapshot(take(bytes, history)?)?;
                *target = playing;
            }
            (
                Self::Effect { bypass, history },
                NodeState::Effect {
                    effect, bypass: target, ..
                },
            ) => {
                effect.restore_snapshot(take(bytes, history)?)?;
                *target = bypass;
            }
            (Self::Clip(history), NodeState::Clip { clip, .. }) => clip.load_snapshot(take(bytes, history)?)?,
            (Self::Delay(history), NodeState::Delay(delay)) => delay.restore_recorded(history)?,
            (Self::OnStart(value), NodeState::OnStart(target)) => *target = value,
            (Self::Interval(phase), NodeState::Interval { phase: target, period })
                if (0.0..=*period).contains(&phase) =>
            {
                *target = phase
            }
            (Self::SampleHold(value), NodeState::SampleHold { value: target, .. }) => {
                **target = value.prepare(target)?
            }
            (Self::Wind(state), NodeState::Wind(wind)) => wind.restore(state)?,
            (Self::Modal { ringing, modes }, NodeState::Modal(modal)) => modal.restore(&modes, ringing)?,
            (
                Self::Stateless,
                NodeState::Input(_)
                | NodeState::Constant(_)
                | NodeState::Gain { .. }
                | NodeState::Mix { .. }
                | NodeState::Math(_)
                | NodeState::Greater
                | NodeState::Select
                | NodeState::TriggerMerge
                | NodeState::TriggerGate,
            ) => {}
            _ => return Err(AudioProcessorSnapshotError::InvalidState),
        }
        Ok(())
    }
}

pub(super) fn history(node: &NodeState) -> Result<Option<BorrowedNodeSnapshot<'_>>, AudioProcessorSnapshotError> {
    match node {
        NodeState::Oscillator { source, .. } => BorrowedNodeSnapshot::oscillator(source).map(Some),
        NodeState::Granular { source, .. } => BorrowedNodeSnapshot::granular(source).map(Some),
        NodeState::Effect { effect, .. } => BorrowedNodeSnapshot::new(effect.as_ref()).map(Some),
        NodeState::Clip { clip, .. } => BorrowedNodeSnapshot::graph_clip(clip.as_ref()).map(Some),
        _ => Ok(None),
    }
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Result<&'a [u8], AudioProcessorSnapshotError> {
    let (state, remaining) = bytes
        .split_at_checked(length)
        .ok_or(AudioProcessorSnapshotError::InvalidState)?;
    *bytes = remaining;
    Ok(state)
}

#[cfg(test)]
#[path = "../../tests/source_graph/runtime/snapshot/nodes.rs"]
mod tests;
