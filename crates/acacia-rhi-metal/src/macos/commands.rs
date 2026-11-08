use acacia_rhi::{
    FrameOperation, GraphicsCapabilities, OrderedSubmission, RhiError, RhiResult,
    SubmissionCatalog, SubmissionId, SurfaceFrameHandle, collect_access_plan,
};
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue};

use super::{
    device::{InflightSubmission, MetalDevice},
    resources::{CommittedCommandBuffer, NativeBuffer},
    timestamps::TimestampOrdering,
};

fn validate_submission<'a>(
    submission: &OrderedSubmission,
    validation_context: impl FnOnce() -> (&'a GraphicsCapabilities, &'a dyn SubmissionCatalog),
) -> RhiResult<()> {
    #[cfg(feature = "submit-validation")]
    {
        let (capabilities, catalog) = validation_context();
        submission.validate(capabilities, catalog)?;
    }
    #[cfg(not(feature = "submit-validation"))]
    let _ = (submission, validation_context);
    Ok(())
}

impl MetalDevice {
    pub(crate) fn submit_impl(
        &self,
        submission: OrderedSubmission,
        present_frames: &[SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
        self.check_lost()?;
        self.reap_completed()?;
        validate_submission(&submission, || (&self.info.capabilities, self))?;
        let mut plan = collect_access_plan(&submission, self)?;
        let direct = self.take_direct_writes(&submission, &mut plan);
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
        let mut timestamp_ordering = TimestampOrdering::default();
        let operations = submission
            .packets
            .iter()
            .flat_map(|packet| &packet.operations);
        for (index, operation) in operations.enumerate() {
            match operation {
                FrameOperation::Transfer(packet) => {
                    self.encode_transfer(
                        &command_buffer,
                        packet,
                        index,
                        &direct,
                        &mut staging,
                        &mut timestamp_ordering,
                    )?;
                }
                FrameOperation::Compute(packet) => {
                    self.encode_compute(&command_buffer, packet, &mut timestamp_ordering)?;
                }
                FrameOperation::Render(packet) => {
                    self.encode_render(&command_buffer, packet, &mut timestamp_ordering)?;
                }
            }
        }
        let id = SubmissionId::new(self.submissions.lock().next_id).ok_or_else(|| {
            RhiError::ResourceExhausted {
                reason: "Metal submission ID space is exhausted".to_string(),
            }
        })?;
        if !present_frames.is_empty() {
            let mut frames = self.surface_frames.lock();
            for (index, token) in present_frames.iter().enumerate() {
                if present_frames[..index].contains(token) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "surface presentation",
                        reason: "a surface frame was scheduled more than once".to_string(),
                    });
                }
                let frame = frames.get(*token)?;
                if frame.presentation_scheduled {
                    return Err(RhiError::InvalidDescriptor {
                        object: "surface presentation",
                        reason: "surface frame presentation was already scheduled".to_string(),
                    });
                }
            }
            for token in present_frames {
                let frame = frames.get_mut(*token)?;
                let drawable =
                    objc2::runtime::ProtocolObject::<dyn objc2_metal::MTLDrawable>::from_ref(
                        &*frame.drawable.0,
                    );
                command_buffer.presentDrawable(drawable);
                frame.presentation_scheduled = true;
            }
        }
        self.write_directly(&direct)?;
        {
            let mut submissions = self.submissions.lock();
            debug_assert_eq!(SubmissionId::new(submissions.next_id), Some(id));
            submissions.next_id = submissions.next_id.checked_add(1).unwrap_or(0);
            submissions.latest_submitted = Some(id);
            let command_buffer = CommittedCommandBuffer::commit(command_buffer);
            self.mark_buffers_used(&plan, id);
            self.mark_timestamp_writes(&submission, id);
            submissions.inflight.push_back(InflightSubmission {
                id,
                command_buffer,
                staging,
                _timestamp_event: timestamp_ordering.into_event(),
            });
        }
        Ok(id)
    }
}

#[cfg(all(test, not(feature = "submit-validation")))]
#[path = "../tests/macos/commands/mod.rs"]
mod tests;
