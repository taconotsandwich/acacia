use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::*;
use crate::AudioError;
use crate::command_capture::graph_inputs::{
    GraphInputApplication, GraphInputDisposition, GraphInputReceipt, RecordedGraphInput,
};

#[derive(Debug)]
struct Event {
    at: u64,
    index: usize,
    value: Sample,
    receipt: Option<Arc<GraphInputReceipt>>,
}

impl Drop for Event {
    fn drop(&mut self) {
        if let Some(receipt) = &self.receipt {
            receipt.discarded();
        }
    }
}

pub(crate) struct GraphControl {
    pub(crate) id: u64,
    producer: std::sync::Mutex<rtrb::Producer<Event>>,
    retired: std::sync::Mutex<rtrb::Consumer<Arc<GraphInputReceipt>>>,
    available: Arc<AtomicUsize>,
    inputs: Arc<[super::super::GraphInterfacePin]>,
    capture: Option<(
        Arc<crate::command_capture::CaptureSlot>,
        Arc<crate::DspClock>,
    )>,
}

impl std::fmt::Debug for GraphControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphControl")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) struct PendingControls {
    consumer: rtrb::Consumer<Event>,
    retired: rtrb::Producer<Arc<GraphInputReceipt>>,
    retained: Vec<Arc<GraphInputReceipt>>,
    available: Arc<AtomicUsize>,
    events: Vec<Event>,
    pub(crate) tick: u64,
    order: u64,
    pub(crate) replay: Option<crate::command_capture::graph_replay::ReplayGraphInputs>,
}

impl GraphControl {
    pub(crate) fn bind_capture(
        &mut self,
        capture: Arc<crate::command_capture::CaptureSlot>,
        clock: Arc<crate::DspClock>,
    ) {
        self.capture = Some((capture, clock));
    }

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
        let retired = self
            .retired
            .get_mut()
            .expect("graph retirement consumer is never locked");
        while retired.pop().is_ok() {}
        let mut send = |receipt| {
            self.available
                .try_update(Ordering::AcqRel, Ordering::Relaxed, |room| {
                    room.checked_sub(1)
                })
                .map_err(|_| AudioError::CommandQueueFull)?;
            let event = Event {
                at,
                index,
                value: value.map_or(Sample::Trigger(true), Sample::from),
                receipt,
            };
            if producer.push(event).is_err() {
                self.available.fetch_add(1, Ordering::Release);
                return Err(AudioError::CommandQueueFull);
            }
            Ok(())
        };
        if let Some((capture, clock)) = &self.capture {
            capture.submit_graph_input(
                RecordedGraphInput {
                    sequence: 0,
                    graph_id: self.id,
                    input: index,
                    at,
                    value,
                    submitted_dsp_sample: clock.current_samples(),
                    disposition: GraphInputDisposition::Queued,
                    application: None,
                },
                send,
            )
        } else {
            send(None)
        }
    }
}

impl PendingControls {
    pub(super) fn snapshot_position(&self) -> Option<(u64, u64)> {
        (self.events.is_empty() && self.consumer.slots() == 0 && self.replay.is_none())
            .then_some((self.tick, self.order))
    }

    pub(super) fn restore_position(
        &mut self,
        tick: u64,
        order: u64,
    ) -> Result<(), crate::DspSnapshotError> {
        if !self.events.is_empty() || self.consumer.slots() != 0 {
            return Err(crate::DspSnapshotError::InvalidState);
        }
        self.tick = tick;
        self.order = order;
        Ok(())
    }

    pub(super) fn new(
        capacity: usize,
        inputs: &[super::super::GraphInterfacePin],
    ) -> (Self, GraphControl) {
        let (producer, consumer) = rtrb::RingBuffer::new(capacity);
        // Each send drains this ring before admitting one input. C+1 covers
        // the C outstanding inputs plus that admission racing the drain.
        let (retire, retired) = rtrb::RingBuffer::new(capacity + 1);
        let available = Arc::new(AtomicUsize::new(capacity));
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        (
            Self {
                consumer,
                retired: retire,
                retained: Vec::with_capacity(capacity),
                available: Arc::clone(&available),
                events: Vec::with_capacity(capacity),
                tick: 0,
                order: 0,
                replay: None,
            },
            GraphControl {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                producer: std::sync::Mutex::new(producer),
                retired: std::sync::Mutex::new(retired),
                available,
                inputs: inputs.into(),
                capture: None,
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
        for mut event in self.events.drain(..due) {
            values[event.index] = event.value;
            if let Some(receipt) = event.receipt.take() {
                receipt.applied(GraphInputApplication {
                    sample_index: self.tick,
                    dsp_sample: at,
                    order: self.order,
                });
                if let Err(rtrb::PushError::Full(receipt)) = self.retired.push(receipt) {
                    // With an abandoned controller, no more inputs can arrive.
                    // Retain its at-most-C receipts until off-thread reclamation.
                    self.retained.push(receipt);
                }
            }
            self.order += 1;
        }
        if due != 0 {
            self.available.fetch_add(due, Ordering::Release);
        }
        if let Some(replay) = &mut self.replay {
            while let Some((index, value)) = replay.next(self.tick, at) {
                values[index] = value.map_or(Sample::Trigger(true), Sample::from);
            }
        }
        self.tick += 1;
    }
}
