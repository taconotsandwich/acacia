use super::*;
use acacia_audio_source_graph::{
    GraphInputCapture, GraphInputDisposition, GraphInputReceipt, GraphInputSender,
    RecordedGraphInput,
};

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

impl GraphInputCapture for CaptureSlot {
    fn submit_graph_input(
        &self,
        mut record: RecordedGraphInput,
        sender: &mut dyn GraphInputSender,
    ) -> Result<(), AudioError> {
        let owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(shared) = owner.upgrade() else {
            return sender.send(None);
        };
        if !shared.timeline.active() && !shared.timeline.has_inflight() {
            return sender.send(None);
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
            sender.send(None)?;
            data.status.accepted_graph_inputs += 1;
            data.status.missed_graph_inputs += 1;
            return Ok(());
        };
        sender.send(Some(Arc::clone(&receipt)))?;
        data.status.accepted_graph_inputs += 1;
        data.status.payload_bytes += size;
        data.graph_inputs
            .push(PendingGraphInput { record, receipt });
        Ok(())
    }
}
