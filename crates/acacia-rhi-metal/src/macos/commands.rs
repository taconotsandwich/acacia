use acacia_rhi::{FrameOperation, OrderedSubmission, RhiError, RhiResult, SubmissionId};
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue};

use super::{
    device::{InflightSubmission, MetalDevice},
    resources::NativeBuffer,
};

impl MetalDevice {
    pub(crate) fn submit_impl(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        self.check_lost()?;
        self.reap_completed()?;
        submission.validate(&self.info.capabilities)?;
        let command_buffer = self
            .queue
            .commandBuffer()
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal command queue stopped creating command buffers".to_string(),
            })?;
        if let Some(label) = submission.label.as_deref() {
            command_buffer.setLabel(Some(&NSString::from_str(label)));
        }
        let mut staging = Vec::<NativeBuffer>::new();
        let mut operation_index = 0;
        for command_packet in &submission.packets {
            for operation in &command_packet.operations {
                match operation {
                    FrameOperation::Transfer(packet) => {
                        self.encode_transfer(
                            &command_buffer,
                            packet,
                            operation_index,
                            &mut staging,
                        )?;
                    }
                    FrameOperation::Compute(packet) => {
                        self.encode_compute(&command_buffer, packet, operation_index)?;
                    }
                    FrameOperation::Render(packet) => {
                        self.encode_render(&command_buffer, packet, operation_index)?;
                    }
                }
                operation_index += 1;
            }
        }
        let id = {
            let mut submissions = self.submissions.lock();
            let id = SubmissionId::new(submissions.next_id).ok_or_else(|| {
                RhiError::ResourceExhausted {
                    reason: "Metal submission ID space is exhausted".to_string(),
                }
            })?;
            submissions.next_id = submissions.next_id.checked_add(1).unwrap_or(0);
            submissions.latest_submitted = Some(id);
            command_buffer.commit();
            submissions.inflight.push_back(InflightSubmission {
                id,
                command_buffer,
                _staging: staging,
            });
            id
        };
        Ok(id)
    }
}
