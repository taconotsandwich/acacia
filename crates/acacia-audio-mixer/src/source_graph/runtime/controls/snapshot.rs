use super::*;
use acacia_audio_effects::DspSnapshotError;

use crate::source_graph::runtime::snapshot::values::SavedSample;

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};

#[derive(Serialize, Deserialize)]
pub(in crate::source_graph::runtime) struct SavedEvent<V = SavedSample> {
    id: u64,
    at: u64,
    index: usize,
    value: V,
}
test_access! {

pub(in crate::source_graph::runtime) struct Events<'a>(&'a PendingControls);
}

impl Serialize for Events<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.events.len()))?;
        for event in &self.0.events {
            sequence.serialize_element(&SavedEvent {
                id: event.id,
                at: event.at,
                index: event.index,
                value: SavedSample::capture(&event.value),
            })?;
        }
        sequence.end()
    }
}

impl PendingControls {
    test_access! {
        pub(in crate::source_graph::runtime) fn snapshot(
            &self,
        ) -> Result<(u64, u64, Events<'_>), DspSnapshotError> {
            if self.replay.is_some() || (!self.capture_prepared && self.consumer.slots() != 0) {
                return Err(DspSnapshotError::Unsupported);
            }
            // Capture admission serializes with the producer. Inputs arriving after
            // prepare_capture are recorded separately; this vector is now stable.
            Ok((self.tick, self.order, Events(self)))
        }
    }

    pub(in crate::source_graph::runtime) fn restore(
        &mut self,
        tick: u64,
        order: u64,
        saved: Vec<SavedEvent>,
        inputs: &[Sample],
    ) -> Result<(), DspSnapshotError> {
        if !self.is_empty()
            || saved.len() > self.capacity
            || tick == u64::MAX
            || order.checked_add(saved.len() as u64).is_none()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        if let Some(replay) = &mut self.replay {
            replay.restore_position(tick, order)?;
        }
        let mut identities = std::collections::BTreeSet::new();
        let mut previous = None;
        for event in saved {
            if event.id == 0
                || !identities.insert(event.id)
                || previous.is_some_and(|at| event.at < at)
            {
                return Err(DspSnapshotError::InvalidState);
            }
            previous = Some(event.at);
            let expected = inputs
                .get(event.index)
                .ok_or(DspSnapshotError::InvalidState)?;
            let value = event.value.prepare(expected)?;
            let control = match value {
                Sample::Float(value) if value.is_finite() => Some(GraphValue::Float(value)),
                Sample::Integer(value) => Some(GraphValue::Integer(value)),
                Sample::Boolean(value) => Some(GraphValue::Boolean(value)),
                Sample::Trigger(true) => None,
                _ => return Err(DspSnapshotError::InvalidState),
            };
            if let Some(replay) = &self.replay
                && replay.contains_pending(event.id, event.at, event.index, control, tick)?
            {
                continue;
            }
            self.events.push(Event {
                id: event.id,
                at: event.at,
                index: event.index,
                value,
                receipt: None,
            });
        }
        self.credits
            .available
            .store(self.capacity - self.events.len(), Ordering::Release);
        self.tick = tick;
        self.order = order;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/source_graph/runtime/controls/snapshot.rs"]
mod tests;
