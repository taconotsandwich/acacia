#[cfg(feature = "submit-validation")]
use acacia_rhi::collect_access_plan;
use acacia_rhi::{
    FrameOperation, GraphicsCapabilities, OrderedSubmission, RhiError, RhiResult,
    SubmissionCatalog, SubmissionId,
};
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue};

use super::{
    device::{InflightSubmission, MetalDevice},
    resources::NativeBuffer,
};

fn validate_submission<'a>(
    submission: &OrderedSubmission,
    validation_context: impl FnOnce() -> (&'a GraphicsCapabilities, &'a dyn SubmissionCatalog),
) -> RhiResult<()> {
    #[cfg(feature = "submit-validation")]
    {
        let (capabilities, catalog) = validation_context();
        submission.validate(capabilities, catalog)?;
        // The discarded plan keeps the access walk honest until a backend consumes it.
        collect_access_plan(submission, catalog)?;
    }
    #[cfg(not(feature = "submit-validation"))]
    let _ = (submission, validation_context);
    Ok(())
}

impl MetalDevice {
    pub(crate) fn submit_impl(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        self.check_lost()?;
        self.reap_completed()?;
        validate_submission(&submission, || (&self.info.capabilities, self))?;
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
        for command_packet in &submission.packets {
            for operation in &command_packet.operations {
                match operation {
                    FrameOperation::Transfer(packet) => {
                        self.encode_transfer(&command_buffer, packet, &mut staging)?;
                    }
                    FrameOperation::Compute(packet) => {
                        self.encode_compute(&command_buffer, packet)?;
                    }
                    FrameOperation::Render(packet) => {
                        self.encode_render(&command_buffer, packet)?;
                    }
                }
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

#[cfg(all(test, not(feature = "submit-validation")))]
mod tests {
    use acacia_rhi::{
        CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation, OrderedSubmission,
    };

    use super::validate_submission;

    #[test]
    fn invalid_submission_reaches_metal_when_submit_validation_is_disabled() {
        let submission = OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
                })],
            }],
        };

        validate_submission(&submission, || {
            panic!("disabled submit validation requested Metal resources")
        })
        .expect("a dispatch without a pipeline passes the disabled submit validator");
    }
}
