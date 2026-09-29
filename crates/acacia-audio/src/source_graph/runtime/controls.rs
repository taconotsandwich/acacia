use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::AudioError;

#[derive(Debug, Clone, Copy)]
struct Event {
    at: u64,
    index: usize,
    value: Sample,
}

#[derive(Debug)]
pub(crate) struct GraphControl {
    producer: std::sync::Mutex<rtrb::Producer<Event>>,
    available: Arc<AtomicUsize>,
    inputs: Arc<[super::super::GraphInterfacePin]>,
}

#[derive(Debug)]
pub(super) struct PendingControls {
    consumer: rtrb::Consumer<Event>,
    available: Arc<AtomicUsize>,
    events: Vec<Event>,
}

impl GraphControl {
    pub(crate) fn inputs(&self) -> &[crate::GraphInterfacePin] {
        &self.inputs
    }

    pub(crate) fn send(
        &mut self,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError> {
        let signal = value.map_or(GraphSignal::Trigger, GraphValue::signal);
        let Some(index) = self
            .inputs
            .iter()
            .position(|pin| pin.name == name && pin.signal == signal)
        else {
            return Err(AudioError::InvalidParameter {
                name: "graph input",
                reason: "unknown name or mismatched value type",
            });
        };
        if matches!(value, Some(GraphValue::Float(value)) if !value.is_finite()) {
            return Err(AudioError::InvalidParameter {
                name: "graph input",
                reason: "float must be finite",
            });
        }
        let producer = self
            .producer
            .get_mut()
            .expect("graph producer is never locked");
        if producer.is_abandoned() {
            return Err(AudioError::NoVoiceSlot);
        }
        self.available
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |room| {
                room.checked_sub(1)
            })
            .map_err(|_| AudioError::CommandQueueFull)?;
        let event = Event {
            at,
            index,
            value: value.map_or(Sample::Trigger(true), Sample::from),
        };
        if producer.push(event).is_err() {
            self.available.fetch_add(1, Ordering::Release);
            return Err(AudioError::CommandQueueFull);
        }
        Ok(())
    }
}

impl PendingControls {
    pub(super) fn new(
        capacity: usize,
        inputs: &[super::super::GraphInterfacePin],
    ) -> (Self, GraphControl) {
        let (producer, consumer) = rtrb::RingBuffer::new(capacity);
        let available = Arc::new(AtomicUsize::new(capacity));
        (
            Self {
                consumer,
                available: Arc::clone(&available),
                events: Vec::with_capacity(capacity),
            },
            GraphControl {
                producer: std::sync::Mutex::new(producer),
                available,
                inputs: inputs.into(),
            },
        )
    }

    pub(super) fn apply(&mut self, at: u64, values: &mut [Sample]) {
        while let Ok(event) = self.consumer.pop() {
            // Credits cover this vector as well as the queue. Stable insertion
            // preserves submission order for equal timestamps without allocation.
            let index = self.events.partition_point(|queued| queued.at <= event.at);
            self.events.insert(index, event);
        }
        let due = self.events.partition_point(|event| event.at <= at);
        for event in self.events.drain(..due) {
            values[event.index] = event.value;
        }
        if due != 0 {
            self.available.fetch_add(due, Ordering::Release);
        }
    }
}
