use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use super::*;
use crate::GraphValue;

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
    pub graph_id: u64,
    pub input: usize,
    pub at: u64,
    /// None denotes a trigger.
    pub value: Option<GraphValue>,
    pub submitted_dsp_sample: u64,
    pub disposition: GraphInputDisposition,
    pub application: Option<GraphInputApplication>,
}

#[derive(Debug, Default)]
pub(crate) struct GraphInputReceipt {
    state: AtomicU8,
    sample_index: AtomicU64,
    dsp_sample: AtomicU64,
    order: AtomicU64,
}

impl GraphInputReceipt {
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

impl CaptureSlot {
    pub(crate) fn submit_graph_input(
        &self,
        mut record: RecordedGraphInput,
        send: impl FnOnce(Option<Arc<GraphInputReceipt>>) -> Result<(), AudioError>,
    ) -> Result<(), AudioError> {
        if !self.active.load(Ordering::Acquire) && !self.draining.load(Ordering::Acquire) {
            return send(None);
        }
        let owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(shared) = owner.upgrade() else {
            self.draining.store(false, Ordering::Release);
            return send(None);
        };
        // Stop seals new blocks, but inputs can still arrive during a callback
        // whose entire output belongs to this capture. Keep recording those
        // inputs until that callback publishes its completion.
        if !shared.timeline.active() && !shared.timeline.has_inflight() {
            self.draining.store(false, Ordering::Release);
            return send(None);
        }
        let mut data = shared.data.lock().unwrap_or_else(PoisonError::into_inner);
        record.sequence = data.status.accepted_graph_inputs;
        let size = (data.records.len() + data.graph_inputs.len() < data.options.max_commands)
            .then(|| {
                commands::encoded_size(
                    &record,
                    data.options.max_payload_bytes - data.status.payload_bytes,
                )
            })
            .flatten();
        let Some(size) = size else {
            send(None)?;
            data.status.accepted_graph_inputs += 1;
            data.status.missed_graph_inputs += 1;
            return Ok(());
        };
        let receipt = Arc::new(GraphInputReceipt::default());
        send(Some(Arc::clone(&receipt)))?;
        data.status.accepted_graph_inputs += 1;
        data.status.payload_bytes += size;
        data.graph_inputs
            .push(PendingGraphInput { record, receipt });
        Ok(())
    }
}
