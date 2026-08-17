use std::{collections::VecDeque, sync::Arc};

use acacia_rhi::{
    collect_access_plan, validation::ValidationResolver, FrameOperation, GraphicsCapabilities,
    OrderedSubmission, PollMode, RenderCommand, RhiError, RhiResult, SubmissionId,
    SubmissionProgress,
};
use ash::vk;

use super::{
    barriers::validate_render_pass_hazards,
    device::{lock, VulkanDevice},
    error::backend_error,
    recording::record_submission,
    submission_lifetime::{OwnedFence, RecordedSubmission},
};

pub(super) struct InflightSubmission {
    id: SubmissionId,
    fence: OwnedFence,
    recording: RecordedSubmission,
}

impl InflightSubmission {
    fn fence(&self) -> vk::Fence {
        self.fence.value()
    }

    fn retire(self) {
        let Self {
            id: _,
            fence,
            recording,
        } = self;
        drop(fence);
        recording.retire();
    }
}

pub(super) struct SubmissionIdCounter {
    next: u64,
}

impl Default for SubmissionIdCounter {
    fn default() -> Self {
        Self { next: 1 }
    }
}

impl SubmissionIdCounter {
    pub fn current(&self) -> RhiResult<SubmissionId> {
        SubmissionId::new(self.next).ok_or_else(|| RhiError::ResourceExhausted {
            reason: "Vulkan submission ID space is exhausted".to_string(),
        })
    }

    pub fn advance(&mut self) {
        self.next = self.next.checked_add(1).unwrap_or(0);
    }
}

#[derive(Default)]
pub(super) struct SubmissionState {
    ids: SubmissionIdCounter,
    latest_submitted: Option<SubmissionId>,
    latest_completed: Option<SubmissionId>,
    inflight: VecDeque<InflightSubmission>,
}

impl VulkanDevice {
    pub(super) fn submit_impl(&self, submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        validate_supported(&submission)?;
        validate_submission(&submission, || (&self.adapter().capabilities, self))?;
        let plan = collect_access_plan(&submission, self)?;
        validate_render_pass_hazards(&submission, &plan)?;

        // RhiDevice::submit acquires api_gate before entering this method. Holding that lock across
        // both lowering and vkQueueSubmit serializes concurrent callers, so barrier state updates
        // are committed in exactly the total order observed by the single Vulkan queue.
        let lowering = self.barrier_state.lower(&plan, self)?;
        let recording = record_submission(self, &submission, &lowering.schedule)?;
        let fence = OwnedFence::new(Arc::clone(&self.owner))?;
        let command_buffers = [recording.command_buffer()];
        let submit_info = vk::SubmitInfo::default().command_buffers(&command_buffers);
        let submit_infos = [submit_info];
        let mut submissions = lock(&self.submissions);
        let id = submissions.ids.current()?;
        // SAFETY: api_gate provides the queue's required external synchronization; command_buffer
        // is executable, every referenced object is retained in recording, and fence is unsignaled.
        unsafe {
            self.owner
                .raw()
                .queue_submit(self.owner.queue(), &submit_infos, fence.value())
        }
        .map_err(|error| backend_error("failed to submit Vulkan command buffer", error))?;
        drop(self.barrier_state.commit(lowering));
        submissions.ids.advance();
        submissions.latest_submitted = Some(id);
        submissions.inflight.push_back(InflightSubmission {
            id,
            fence,
            recording,
        });
        Ok(id)
    }

    pub(super) fn poll_impl(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        let mut submissions = lock(&self.submissions);
        if let PollMode::WaitFor(target) = mode {
            let target_fence = submissions
                .inflight
                .iter()
                .find(|submission| submission.id == target)
                .map(InflightSubmission::fence);
            if let Some(fence) = target_fence {
                // SAFETY: the submission mutex prevents this fence from being retired while the
                // wait is active; waiting does not require queue external synchronization.
                unsafe { self.owner.raw().wait_for_fences(&[fence], true, u64::MAX) }.map_err(
                    |error| backend_error("failed to wait for Vulkan submission", error),
                )?;
            }
        }
        reap_completed(&self.owner, &mut submissions)?;
        Ok(SubmissionProgress {
            latest_submitted: submissions.latest_submitted,
            latest_completed: submissions.latest_completed,
        })
    }

    pub(super) fn retire_all_submissions(&self) {
        let pending: Vec<_> = {
            let mut submissions = lock(&self.submissions);
            submissions.inflight.drain(..).collect()
        };
        for submission in pending {
            submission.retire();
        }
    }
}

fn validate_submission<'a>(
    submission: &OrderedSubmission,
    validation_context: impl FnOnce() -> (&'a GraphicsCapabilities, &'a dyn ValidationResolver),
) -> RhiResult<()> {
    #[cfg(feature = "submit-validation")]
    {
        let (capabilities, resolver) = validation_context();
        submission.validate(capabilities, resolver)?;
    }
    #[cfg(not(feature = "submit-validation"))]
    let _ = (submission, validation_context);
    Ok(())
}

pub(super) fn validate_supported(submission: &OrderedSubmission) -> RhiResult<()> {
    for packet in &submission.packets {
        for operation in &packet.operations {
            match operation {
                FrameOperation::Compute(compute) => {
                    if compute.timestamp_writes.is_some() {
                        return Err(RhiError::Unsupported {
                            operation: "Vulkan compute pass timestamp writes",
                        });
                    }
                }
                FrameOperation::Render(render) => {
                    if render.descriptor.timestamp_writes.is_some() {
                        return Err(RhiError::Unsupported {
                            operation: "Vulkan render pass timestamp writes",
                        });
                    }
                    if render.descriptor.occlusion_query_set.is_some() {
                        return Err(RhiError::Unsupported {
                            operation: "Vulkan render pass occlusion query set",
                        });
                    }
                    for command in &render.commands {
                        let operation = match command {
                            RenderCommand::BeginOcclusionQuery(_) => {
                                Some("Vulkan render BeginOcclusionQuery")
                            }
                            RenderCommand::EndOcclusionQuery => {
                                Some("Vulkan render EndOcclusionQuery")
                            }
                            _ => None,
                        };
                        if let Some(operation) = operation {
                            return Err(RhiError::Unsupported { operation });
                        }
                    }
                }
                FrameOperation::Transfer(_) => {}
            }
        }
    }
    Ok(())
}

fn reap_completed(
    owner: &super::device::DeviceOwner,
    submissions: &mut SubmissionState,
) -> RhiResult<()> {
    loop {
        let Some(front) = submissions.inflight.front() else {
            break;
        };
        // SAFETY: the submission mutex keeps front and its live fence stable for this query.
        let signaled = unsafe { owner.raw().get_fence_status(front.fence()) }
            .map_err(|error| backend_error("failed to query Vulkan submission fence", error))?;
        if !signaled {
            break;
        }
        let completed = submissions
            .inflight
            .pop_front()
            .expect("the queried front submission remains present");
        submissions.latest_completed = Some(completed.id);
        completed.retire();
    }
    Ok(())
}

#[cfg(all(test, not(feature = "submit-validation")))]
mod tests {
    use acacia_rhi::{
        CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation, OrderedSubmission,
    };

    use super::validate_submission;

    #[test]
    fn invalid_submission_reaches_vulkan_when_submit_validation_is_disabled() {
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
            panic!("disabled submit validation requested Vulkan resources")
        })
        .expect("a dispatch without a pipeline passes the disabled submit validator");
    }
}
