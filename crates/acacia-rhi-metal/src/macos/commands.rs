#[cfg(feature = "submit-validation")]
use acacia_rhi::collect_access_plan;
use acacia_rhi::{
    FrameOperation, GraphicsCapabilities, OrderedSubmission, RhiError, RhiResult,
    SubmissionCatalog, SubmissionId, SurfaceFrameHandle,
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
    pub(crate) fn submit_impl(
        &self,
        submission: OrderedSubmission,
        present_frames: &[SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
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
                        &*frame.drawable,
                    );
                command_buffer.presentDrawable(drawable);
                frame.presentation_scheduled = true;
            }
        }
        {
            let mut submissions = self.submissions.lock();
            debug_assert_eq!(SubmissionId::new(submissions.next_id), Some(id));
            submissions.next_id = submissions.next_id.checked_add(1).unwrap_or(0);
            submissions.latest_submitted = Some(id);
            command_buffer.commit();
            submissions.inflight.push_back(InflightSubmission {
                id,
                command_buffer,
                staging,
            });
        }
        Ok(id)
    }
}

#[cfg(all(test, not(feature = "submit-validation")))]
#[path = "../tests/macos/commands/mod.rs"]
mod tests;
