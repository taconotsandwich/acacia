#[cfg(debug_assertions)]
use std::thread::ThreadId;
use std::{
    collections::VecDeque,
    sync::{Arc, atomic::Ordering},
};

use acacia_rhi::{
    AccessPlan, BufferHandle, FrameOperation, GraphicsCapabilities, OrderedSubmission, PollMode, RenderCommand,
    RhiError, RhiResult, SubmissionId, SubmissionProgress, SurfaceFrameHandle, collect_access_plan,
    validation::ValidationResolver,
};
use ash::vk;

use super::{
    barriers::validate_render_pass_hazards,
    device::{VulkanDevice, lock},
    error::backend_error,
    recording::record_submission,
    staging::StagingBuffer,
    submission_lifetime::{OwnedCommandPool, OwnedFence, RecordedSubmission},
    surface_submission::SurfaceSubmission,
};

pub(super) struct InflightSubmission {
    id: SubmissionId,
    // Shared so a thread can wait for the fence with no lock held while another retires it.
    fence: Arc<OwnedFence>,
    recording: RecordedSubmission,
    #[cfg(debug_assertions)]
    counts_for_transient_age: bool,
    #[cfg(debug_assertions)]
    submitter: ThreadId,
}

impl InflightSubmission {
    fn fence(&self) -> vk::Fence {
        self.fence.value()
    }

    fn retire(self) -> (OwnedCommandPool, Vec<StagingBuffer>) {
        let Self {
            id: _,
            fence,
            recording,
            #[cfg(debug_assertions)]
                counts_for_transient_age: _,
            #[cfg(debug_assertions)]
                submitter: _,
        } = self;
        drop(fence);
        recording.retire()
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
    pub(super) fn submit_impl(
        &self,
        submission: OrderedSubmission,
        surface_frames: &[SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
        validate_supported(&submission)?;
        validate_submission(&submission, || (&self.adapter().capabilities, self))?;
        // Retiring here as well as on poll keeps a caller that never polls from holding
        // every completed submission's staging and resources.
        let latest_completed = {
            let mut submissions = lock(&self.submissions);
            reap_completed(self, &mut submissions)?;
            submissions.latest_completed
        };
        #[cfg(debug_assertions)]
        self.descriptor_pools.check_stale_transients();
        #[cfg(debug_assertions)]
        let counts_for_transient_age = !surface_frames.is_empty()
            || submission.packets.iter().any(|packet| {
                packet
                    .operations
                    .iter()
                    .any(|operation| !matches!(operation, FrameOperation::Transfer(_)))
            });
        let mut plan = collect_access_plan(&submission, self)?;
        validate_render_pass_hazards(&submission, &plan)?;
        let direct = self.take_direct_writes(&submission, &mut plan, latest_completed);

        // RhiDevice::submit acquires api_gate before entering this method. Holding that lock across
        // both lowering and vkQueueSubmit serializes concurrent callers, so barrier state updates
        // are committed in exactly the total order observed by the single Vulkan queue.
        let surfaces = SurfaceSubmission::for_access_plan(self, &plan, surface_frames)?;
        let video_syncs = self.pending_video_syncs.peek_for_accesses(&plan.textures);
        let video_ready: Vec<_> = video_syncs.iter().map(|sync| sync.texture).collect();
        let mut lowering = self.barrier_state.lower_with_video(&plan, self, &video_ready)?;
        for synchronization in &surfaces.presentations {
            lowering.finish_surface(*synchronization, self)?;
        }
        let recording = record_submission(self, &submission, &lowering.schedule, &direct, &video_syncs)?;
        let fence = OwnedFence::new(Arc::clone(&self.owner))?;
        let command_buffers = [recording.command_buffer()];
        let mut waits = surfaces.waits.clone();
        for sync in &video_syncs {
            if let Some(semaphore) = sync.wait_semaphore {
                waits.push(semaphore);
            }
        }
        let wait_stages = vec![vk::PipelineStageFlags::ALL_COMMANDS; waits.len()];
        let submit_info = vk::SubmitInfo::default()
            .command_buffers(&command_buffers)
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&wait_stages)
            .signal_semaphores(&surfaces.signals);
        let submit_infos = [submit_info];
        self.write_directly(&direct)?;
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
        self.pending_video_syncs.take_committed(&video_syncs);
        surfaces.commit(&self.surface_frames, &self.surfaces, id);
        mark_buffers_used(self, &plan, id);
        submissions.ids.advance();
        submissions.latest_submitted = Some(id);
        #[cfg(debug_assertions)]
        let submitter = std::thread::current().id();
        #[cfg(debug_assertions)]
        if counts_for_transient_age {
            self.descriptor_pools.note_submitted_submission(submitter);
        }
        submissions.inflight.push_back(InflightSubmission {
            id,
            fence: Arc::new(fence),
            recording,
            #[cfg(debug_assertions)]
            counts_for_transient_age,
            #[cfg(debug_assertions)]
            submitter,
        });
        Ok(id)
    }

    pub(super) fn poll_impl(&self, mode: PollMode) -> RhiResult<SubmissionProgress> {
        if let PollMode::WaitFor(target) = mode {
            self.wait_for_submission(target)?;
        }
        let progress = {
            let mut submissions = lock(&self.submissions);
            reap_completed(self, &mut submissions)?;
            SubmissionProgress {
                latest_submitted: submissions.latest_submitted,
                latest_completed: submissions.latest_completed,
            }
        };
        #[cfg(debug_assertions)]
        self.descriptor_pools.check_stale_transients();
        if matches!(mode, PollMode::WaitFor(_)) {
            lock(&self.owner.pipeline_cache).save(self.owner.raw());
        }
        Ok(progress)
    }

    pub(super) fn reap_completed_submissions(&self) -> RhiResult<Option<SubmissionId>> {
        let latest_completed = {
            let mut submissions = lock(&self.submissions);
            reap_completed(self, &mut submissions)?;
            submissions.latest_completed
        };
        #[cfg(debug_assertions)]
        self.descriptor_pools.check_stale_transients();
        Ok(latest_completed)
    }

    /// Blocks until submission `target` has run, or returns at once when it is no longer in
    /// flight. Takes no lock while the GPU runs, so a caller holding none leaves the device to
    /// every other thread.
    pub(super) fn wait_for_submission(&self, target: SubmissionId) -> RhiResult<()> {
        let fence = lock(&self.submissions)
            .inflight
            .iter()
            .find(|submission| submission.id == target)
            .map(|submission| Arc::clone(&submission.fence));
        let Some(fence) = fence else {
            return Ok(());
        };
        #[cfg(test)]
        self.fence_waits.fetch_add(1, Ordering::SeqCst);
        // SAFETY: the Arc keeps the fence alive until the wait returns, even when another thread
        // retires its submission meanwhile, and waiting needs no external synchronization.
        unsafe { self.owner.raw().wait_for_fences(&[fence.value()], true, u64::MAX) }
            .map_err(|error| backend_error("failed to wait for Vulkan submission", error))
    }

    pub(super) fn buffer_idle_impl(&self, buffer: BufferHandle) -> RhiResult<bool> {
        let mut submissions = lock(&self.submissions);
        let last = SubmissionId::new(lock(&self.buffers).get(buffer)?.last_submission.load(Ordering::Relaxed));
        if !submission_completed(last, submissions.latest_completed) {
            reap_completed(self, &mut submissions)?;
        }
        Ok(submission_completed(last, submissions.latest_completed))
    }

    pub(super) fn retire_all_submissions(&self) {
        let pending: Vec<_> = {
            let mut submissions = lock(&self.submissions);
            submissions.inflight.drain(..).collect()
        };
        for submission in pending {
            let (pool, staging) = submission.retire();
            drop(pool);
            self.staging.recycle(staging);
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
                            RenderCommand::BeginOcclusionQuery(_) => Some("Vulkan render BeginOcclusionQuery"),
                            RenderCommand::EndOcclusionQuery => Some("Vulkan render EndOcclusionQuery"),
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

/// Records that submission `id` uses every buffer in `plan`. Runs with the submission state
/// locked, so a buffer's mark and the completed submissions are read consistently.
fn mark_buffers_used(device: &VulkanDevice, plan: &AccessPlan, id: SubmissionId) {
    let buffers = lock(&device.buffers);
    for access in &plan.buffers {
        // The plan resolved every handle, and api_gate keeps them alive until submit returns.
        if let Ok(buffer) = buffers.get(access.buffer) {
            buffer.last_submission.store(id.value(), Ordering::Relaxed);
        }
    }
}

/// Whether `last`, the latest submission to use a resource, has completed.
pub(super) fn submission_completed(last: Option<SubmissionId>, latest_completed: Option<SubmissionId>) -> bool {
    last.is_none_or(|last| latest_completed.is_some_and(|completed| completed >= last))
}

fn reap_completed(device: &VulkanDevice, submissions: &mut SubmissionState) -> RhiResult<()> {
    while let Some(front) = submissions.inflight.front() {
        // SAFETY: the submission mutex keeps front and its live fence stable for this query.
        let signaled = unsafe { device.owner.raw().get_fence_status(front.fence()) }
            .map_err(|error| backend_error("failed to query Vulkan submission fence", error))?;
        if !signaled {
            break;
        }
        let completed = submissions
            .inflight
            .pop_front()
            .expect("the queried front submission remains present");
        submissions.latest_completed = Some(completed.id);
        #[cfg(debug_assertions)]
        let (counts_for_transient_age, submitter) = (completed.counts_for_transient_age, completed.submitter);
        let (pool, staging) = completed.retire();
        device.command_pools.recycle(pool);
        device.staging.recycle(staging);
        #[cfg(debug_assertions)]
        if counts_for_transient_age {
            device.descriptor_pools.note_completed_submission(submitter);
        }
    }
    Ok(())
}

#[cfg(all(test, not(feature = "submit-validation")))]
#[path = "../tests/vulkan/submission/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/vulkan/queue_wait/mod.rs"]
pub(super) mod queue_wait_tests;
