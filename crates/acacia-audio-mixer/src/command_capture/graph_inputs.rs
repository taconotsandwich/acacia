use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use super::*;
use crate::GraphValue;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphInputDisposition {
    Queued,
    Applied,
    Discarded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphInputApplication {
    /// Samples executed by this graph instance, excluding voice pauses.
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
    /// None denotes a trigger.
    pub value: Option<GraphValue>,
    pub submitted_dsp_sample: u64,
    pub disposition: GraphInputDisposition,
    pub application: Option<GraphInputApplication>,
}
test_access! {

#[derive(Debug)]
pub(crate) struct GraphInputReceipt {
    state: AtomicU8,
    sample_index: AtomicU64,
    dsp_sample: AtomicU64,
    order: AtomicU64,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl GraphInputReceipt {
    fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Self, AudioError> {
        let storage = acacia_audio_capture_api::storage::reserve::<Self, ()>(0, memory)?;
        Ok(Self {
            state: AtomicU8::new(0),
            sample_index: AtomicU64::new(0),
            dsp_sample: AtomicU64::new(0),
            order: AtomicU64::new(0),
            _storage: storage,
        })
    }

    pub(crate) fn applied(&self, at: GraphInputApplication) {
        self.sample_index.store(at.sample_index, Ordering::Relaxed);
        self.dsp_sample.store(at.dsp_sample, Ordering::Relaxed);
        self.order.store(at.order, Ordering::Relaxed);
        self.state.store(1, Ordering::Release);
    }

    pub(crate) fn discarded(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::Release, Ordering::Relaxed);
    }

    fn read(&self) -> (GraphInputDisposition, Option<GraphInputApplication>) {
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

pub(super) struct PendingGraphInput {
    record: RecordedGraphInput,
    receipt: Arc<GraphInputReceipt>,
}
test_access! {

pub(super) fn snapshot(
    data: &Data,
    status: &mut AudioCommandCaptureStatus,
) -> Vec<RecordedGraphInput> {
    data.graph_inputs
        .iter()
        .map(|pending| {
            let mut record = pending.record.clone();
            (record.disposition, record.application) = pending.receipt.read();
            match record.disposition {
                GraphInputDisposition::Queued => status.queued_graph_inputs += 1,
                GraphInputDisposition::Applied => status.applied_graph_inputs += 1,
                GraphInputDisposition::Discarded => status.discarded_graph_inputs += 1,
            }
            record
        })
        .collect()
}
}

impl CaptureSlot {
    test_access! {
        pub(crate) fn submit_graph_input(
            &self,
            mut record: RecordedGraphInput,
            send: impl FnOnce(Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError>,
        ) -> Result<(), AudioError> {
            // Serialize admission with capture start, even when currently inactive.
            // Otherwise an unrecorded input can arrive after the checkpoint drains.
            let owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(shared) = owner.upgrade() else {
                return send(None);
            };
            // Stop seals new blocks, but inputs can still arrive during a callback
            // whose entire output belongs to this capture. Keep recording those
            // inputs until that callback publishes its completion.
            if !shared.timeline.active() && !shared.timeline.has_inflight() {
                return send(None);
            }
            let mut data = shared.data.lock().unwrap_or_else(PoisonError::into_inner);
            record.sequence = data.status.accepted_graph_inputs;
            let size = (data.records.len() + data.graph_inputs.len() < data.options.max_commands)
                .then(|| {
                    acacia_audio_capture_api::json::encoded_size(
                        &record,
                        data.options.max_payload_bytes - data.status.payload_bytes,
                    )
                })
                .flatten()
                .and_then(|size| {
                    GraphInputReceipt::new(&shared.memory)
                        .ok()
                        .map(|receipt| (size, Arc::new(receipt)))
                });
            let Some((size, receipt)) = size else {
                send(None)?;
                data.status.accepted_graph_inputs += 1;
                data.status.missed_graph_inputs += 1;
                return Ok(());
            };
            send(Some(Arc::clone(&receipt)))?;
            data.status.accepted_graph_inputs += 1;
            data.status.payload_bytes += size;
            data.graph_inputs
                .push(PendingGraphInput { record, receipt });
            Ok(())
        }
    }
}
