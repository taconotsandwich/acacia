use super::*;
use acacia_audio_effects::AudioProcessorSnapshotError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

#[cfg(feature = "test-support")]
pub mod nodes;
#[cfg(not(feature = "test-support"))]
mod nodes;
#[cfg(feature = "test-support")]
pub mod values;
#[cfg(not(feature = "test-support"))]
pub(super) mod values;
#[derive(Serialize, Deserialize)]
struct State<N, V, P> {
    channels: usize,
    rate: u32,
    tail_limit: u64,
    tail_remaining: Option<u64>,
    tick: u64,
    order: u64,
    pending: P,
    nodes: N,
    values: V,
    inputs: V,
}

type SnapshotState<'a> = State<nodes::Nodes<'a>, values::Values<'a>, controls::snapshot::Events<'a>>;

impl GraphRenderer {
    fn snapshot(&self) -> Result<SnapshotState<'_>, AudioProcessorSnapshotError> {
        let (tick, order, pending) = self.pending.snapshot()?;
        Ok(State {
            channels: self.channels,
            rate: self.rate,
            tail_limit: self.tail_limit,
            tail_remaining: self.tail_remaining,
            tick,
            order,
            pending,
            nodes: nodes::Nodes(&self.nodes),
            values: values::Values(&self.values),
            inputs: values::Values(&self.input_values),
        })
    }

    pub fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        let header = postcard::experimental::serialized_size(&(*b"SGRF", self.snapshot()?))
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        self.nodes.iter().try_fold(header, |size, node| {
            size.checked_add(nodes::history(&node.state)?.map_or(0, |history| history.byte_len()))
                .ok_or(AudioProcessorSnapshotError::InvalidState)
        })
    }

    pub fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        let mut size = acacia_audio_effects::effects::snapshot::write_value((*b"SGRF", self.snapshot()?), output)?;
        for node in &self.nodes {
            if let Some(history) = nodes::history(&node.state)? {
                let written = history.write(output)?;
                if written != history.byte_len() {
                    return Err(AudioProcessorSnapshotError::InvalidState);
                }
                size = size
                    .checked_add(written)
                    .ok_or(AudioProcessorSnapshotError::InvalidState)?;
            }
        }
        Ok(size)
    }
    pub fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        type Saved = (
            [u8; 4],
            State<Vec<nodes::SavedNode>, Vec<values::SavedSample>, Vec<controls::snapshot::SavedEvent>>,
        );
        let ((magic, saved), mut remaining): (Saved, _) =
            postcard::take_from_bytes(bytes).map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        if magic != *b"SGRF"
            || saved.channels != self.channels
            || saved.rate != self.rate
            || saved.tail_limit != self.tail_limit
            || saved
                .tail_remaining
                .is_some_and(|remaining| remaining > self.tail_limit)
            || saved.nodes.len() != self.nodes.len()
            || saved.values.len() != self.values.len()
            || saved.inputs.len() != self.input_values.len()
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.pending
            .restore(saved.tick, saved.order, saved.pending, &self.input_values)?;
        for (target, saved) in self.values.iter_mut().zip(saved.values) {
            *target = saved.prepare(target)?;
        }
        for (target, saved) in self.input_values.iter_mut().zip(saved.inputs) {
            *target = saved.prepare(target)?;
        }
        for (node, saved) in self.nodes.iter_mut().zip(saved.nodes) {
            saved.restore(&mut node.state, &mut remaining)?;
        }
        if !remaining.is_empty() {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.tail_remaining = saved.tail_remaining;
        Ok(())
    }
}
