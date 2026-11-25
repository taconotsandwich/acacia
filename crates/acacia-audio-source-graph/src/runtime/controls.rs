use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::{
    GraphInputApplication, GraphInputCapture, GraphInputDisposition, GraphInputReceipt,
    GraphInputSender, RecordedGraphInput, ReplayGraphInputs,
};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::MemoryReservation;

use storage::{Credits, Storage};

#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
pub(super) mod snapshot;
#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
mod storage;
test_access! {

#[derive(Debug)]
struct Event {
    id: u64,
    at: u64,
    index: usize,
    value: Sample,
    receipt: Option<Arc<GraphInputReceipt>>,
}
}

impl Drop for Event {
    fn drop(&mut self) {
        if let Some(receipt) = &self.receipt {
            receipt.discarded();
        }
    }
}

struct EventSender<'a> {
    producer: &'a mut rtrb::Producer<Event>,
    credits: &'a Credits,
    id: u64,
    at: u64,
    index: usize,
    value: Option<GraphValue>,
}

impl GraphInputSender for EventSender<'_> {
    fn send(&mut self, receipt: Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError> {
        self.credits
            .available
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |room| {
                room.checked_sub(1)
            })
            .map_err(|_| AudioError::CommandQueueFull)?;
        let event = Event {
            id: self.id,
            at: self.at,
            index: self.index,
            value: self.value.map_or(Sample::Trigger(true), Sample::from),
            receipt,
        };
        if self.producer.push(event).is_err() {
            self.credits.available.fetch_add(1, Ordering::Release);
            return Err(AudioError::CommandQueueFull);
        }
        Ok(())
    }
}

pub struct GraphControl {
    pub(crate) id: u64,
    producer: std::sync::Mutex<rtrb::Producer<Event>>,
    retired: std::sync::Mutex<rtrb::Consumer<Arc<GraphInputReceipt>>>,
    credits: Arc<Credits>,
    inputs: Box<[super::super::GraphInterfacePin]>,
    capture: Option<(
        Arc<dyn GraphInputCapture>,
        Arc<acacia_audio_clock::DspClock>,
    )>,
    _input_storage: MemoryReservation,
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
    credits: Arc<Credits>,
    events: Vec<Event>,
    capacity: usize,
    capture_prepared: bool,
    pub(crate) tick: u64,
    order: u64,
    pub(crate) replay: Option<ReplayGraphInputs>,
    _storage: MemoryReservation,
}

impl GraphControl {
    pub fn bind_capture(
        &mut self,
        capture: Arc<dyn GraphInputCapture>,
        clock: Arc<acacia_audio_clock::DspClock>,
    ) {
        self.capture = Some((capture, clock));
    }

    pub(crate) fn inputs(&self) -> &[crate::GraphInterfacePin] {
        &self.inputs
    }
    test_access! {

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
            let capture = self
                .capture
                .as_ref()
                .map(|(capture, clock)| (Arc::clone(capture), Arc::clone(clock)));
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
            static NEXT_INPUT: AtomicU64 = AtomicU64::new(1);
            let id = NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
            let mut sender = EventSender {
                producer,
                credits: &self.credits,
                id,
                at,
                index,
                value,
            };
            if let Some((capture, clock)) = capture {
                capture.submit_graph_input(
                    RecordedGraphInput {
                        sequence: 0,
                        id,
                        graph_id: self.id,
                        input: index,
                        at,
                        value,
                        submitted_dsp_sample: clock.current_samples(),
                        disposition: GraphInputDisposition::Queued,
                        application: None,
                    },
                    &mut sender,
                )
            } else {
                sender.send(None)
            }
        }
    }
}

impl PendingControls {
    pub(super) fn is_empty(&self) -> bool {
        self.events.is_empty() && self.consumer.slots() == 0
    }

    pub(super) fn new(
        capacity: usize,
        inputs: &[super::super::GraphInterfacePin],
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(Self, GraphControl), AudioError> {
        let storage = Storage::new(capacity, inputs, memory)?;
        let (producer, consumer) = rtrb::RingBuffer::new(capacity);
        // Each send drains this ring before admitting one input. C+1 covers
        // the C outstanding inputs plus that admission racing the drain.
        let (retire, retired) = rtrb::RingBuffer::new(capacity + 1);
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Ok((
            Self {
                consumer,
                retired: retire,
                retained: Vec::with_capacity(capacity),
                credits: Arc::clone(&storage.credits),
                events: Vec::with_capacity(capacity),
                capacity,
                capture_prepared: false,
                tick: 0,
                order: 0,
                replay: None,
                _storage: storage.pending,
            },
            GraphControl {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                producer: std::sync::Mutex::new(producer),
                retired: std::sync::Mutex::new(retired),
                credits: storage.credits,
                inputs: inputs.into(),
                capture: None,
                _input_storage: storage.inputs,
            },
        ))
    }

    fn drain(&mut self) {
        while let Ok(event) = self.consumer.pop() {
            // Credits cover this vector as well as the queue. Stable insertion
            // preserves submission order for equal timestamps without allocation.
            let index = self.events.partition_point(|queued| queued.at <= event.at);
            self.events.insert(index, event);
        }
    }

    pub(super) fn prepare_capture(&mut self) {
        self.drain();
        self.capture_prepared = true;
    }
    test_access! {

        pub(super) fn apply(&mut self, at: u64, values: &mut [Sample]) {
            self.capture_prepared = false;
            self.drain();
            let due = self.events.partition_point(|event| event.at <= at);
            for mut event in self.events.drain(..due) {
                if let Some(replay) = &mut self.replay {
                    replay.apply(self.tick, at, &mut self.order, |index, value| {
                        values[index] = value.map_or(Sample::Trigger(true), Sample::from);
                    });
                }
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
                self.credits.available.fetch_add(due, Ordering::Release);
            }
            if let Some(replay) = &mut self.replay {
                replay.apply(self.tick, at, &mut self.order, |index, value| {
                    values[index] = value.map_or(Sample::Trigger(true), Sample::from);
                });
                replay.finish_sample(self.tick);
            }
            self.tick += 1;
        }
    }
}

#[cfg(test)]
#[path = "../tests/source_graph_control_memory.rs"]
mod memory_tests;
