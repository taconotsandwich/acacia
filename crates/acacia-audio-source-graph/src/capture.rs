use crate::AudioGraphValue;
use acacia_audio_capture_api::ReplayFailure;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_core::{AudioError, AudioMemory};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphInputDisposition {
    Queued,
    Applied,
    Discarded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphInputApplication {
    pub sample_index: u64,
    pub dsp_sample: u64,
    pub order: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraphInput {
    pub sequence: u64,
    pub id: u64,
    pub graph_id: u64,
    pub input: usize,
    pub at: u64,
    pub value: Option<AudioGraphValue>,
    pub submitted_dsp_sample: u64,
    pub disposition: GraphInputDisposition,
    pub application: Option<GraphInputApplication>,
}

#[derive(Debug)]
pub struct GraphInputReceipt {
    state: AtomicU8,
    sample_index: AtomicU64,
    dsp_sample: AtomicU64,
    order: AtomicU64,
    _storage: MemoryReservation,
}

impl GraphInputReceipt {
    pub fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = acacia_audio_capture_api::storage::reserve::<Self, ()>(0, memory)?;
        Ok(Self {
            state: AtomicU8::new(0),
            sample_index: AtomicU64::new(0),
            dsp_sample: AtomicU64::new(0),
            order: AtomicU64::new(0),
            _storage: storage,
        })
    }

    pub fn applied(&self, at: GraphInputApplication) {
        self.sample_index.store(at.sample_index, Ordering::Relaxed);
        self.dsp_sample.store(at.dsp_sample, Ordering::Relaxed);
        self.order.store(at.order, Ordering::Relaxed);
        self.state.store(1, Ordering::Release);
    }

    pub fn discarded(&self) {
        let _ = self.state.compare_exchange(0, 2, Ordering::Release, Ordering::Relaxed);
    }

    pub fn read(&self) -> (GraphInputDisposition, Option<GraphInputApplication>) {
        match self.state.load(Ordering::Acquire) {
            1 => (
                GraphInputDisposition::Applied,
                Some(GraphInputApplication {
                    sample_index: self.sample_index.load(Ordering::Relaxed),
                    dsp_sample: self.dsp_sample.load(Ordering::Relaxed),
                    order: self.order.load(Ordering::Relaxed),
                }),
            ),
            2 => (GraphInputDisposition::Discarded, None),
            _ => (GraphInputDisposition::Queued, None),
        }
    }
}

pub trait GraphInputSender {
    fn send(&mut self, receipt: Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError>;
}

impl<F> GraphInputSender for F
where
    F: FnMut(Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError>,
{
    fn send(&mut self, receipt: Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError> {
        self(receipt)
    }
}

pub trait GraphInputCapture: Send + Sync {
    fn submit_graph_input(
        &self,
        record: RecordedGraphInput,
        sender: &mut dyn GraphInputSender,
    ) -> Result<(), AudioError>;
}

#[derive(Debug, Clone, Copy)]
struct ReplayInput {
    input: usize,
    value: Option<AudioGraphValue>,
    application: GraphInputApplication,
}

#[derive(Debug)]
pub struct ReplayGraphInputs {
    inputs: DspBuffer<ReplayInput>,
    recorded: DspBuffer<RecordedGraphInput>,
    cursor: usize,
    failed: Arc<ReplayFailure>,
}

impl ReplayGraphInputs {
    pub fn new(
        recorded: DspBuffer<RecordedGraphInput>,
        failed: Arc<ReplayFailure>,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let mut events = recorded.iter().filter_map(|record| {
            record.application.map(|application| ReplayInput {
                input: record.input,
                value: record.value,
                application,
            })
        });
        let mut inputs = DspBuffer::try_from_fn(events.clone().count(), memory, |_| {
            Ok(events.next().expect("counted graph applications"))
        })?;
        inputs.sort_unstable_by_key(|event| event.application.order);
        Ok(Self {
            inputs,
            recorded,
            cursor: 0,
            failed,
        })
    }

    fn next(&mut self, tick: u64, dsp_sample: u64, order: u64) -> Option<(usize, Option<AudioGraphValue>)> {
        let next = self.inputs.get(self.cursor)?;
        if next.application.sample_index > tick {
            return None;
        }
        if next.application.sample_index != tick
            || next.application.dsp_sample != dsp_sample
            || next.application.order < order
        {
            self.failed.mark_failed();
            return None;
        }
        if next.application.order > order {
            return None;
        }
        self.cursor += 1;
        Some((next.input, next.value))
    }

    pub fn apply(
        &mut self,
        tick: u64,
        dsp_sample: u64,
        order: &mut u64,
        mut set: impl FnMut(usize, Option<AudioGraphValue>),
    ) {
        while let Some((index, value)) = self.next(tick, dsp_sample, *order) {
            set(index, value);
            *order += 1;
        }
    }

    pub fn finish_sample(&self, tick: u64) {
        if self
            .inputs
            .get(self.cursor)
            .is_some_and(|next| next.application.sample_index <= tick)
        {
            self.failed.mark_failed();
        }
    }

    pub fn restore_position(
        &mut self,
        tick: u64,
        order: u64,
    ) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        for event in &self.inputs {
            if (event.application.sample_index < tick) != (event.application.order < order) {
                return Err(acacia_audio_effects::AudioProcessorSnapshotError::InvalidState);
            }
        }
        self.cursor = self
            .inputs
            .partition_point(|event| event.application.sample_index < tick);
        Ok(())
    }

    pub fn contains_pending(
        &self,
        id: u64,
        at: u64,
        input: usize,
        value: Option<AudioGraphValue>,
        tick: u64,
    ) -> Result<bool, acacia_audio_effects::AudioProcessorSnapshotError> {
        let Ok(index) = self.recorded.binary_search_by_key(&id, |record| record.id) else {
            return Ok(false);
        };
        let record = &self.recorded[index];
        let equal = match (record.value, value) {
            (Some(AudioGraphValue::Float(a)), Some(AudioGraphValue::Float(b))) => a.to_bits() == b.to_bits(),
            (a, b) => a == b,
        };
        if record.at != at
            || record.input != input
            || !equal
            || record
                .application
                .is_some_and(|application| application.sample_index < tick)
        {
            return Err(acacia_audio_effects::AudioProcessorSnapshotError::InvalidState);
        }
        Ok(true)
    }

    pub fn failed(&self) -> bool {
        self.failed.failed()
    }
}
