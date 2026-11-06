use std::sync::atomic::Ordering;

use acacia_rhi::{
    AccessPlan, DirectWrite, OrderedSubmission, RhiError, RhiResult, SubmissionId,
    take_direct_writes,
};

use super::{
    device::{VulkanDevice, lock},
    submission::submission_completed,
};

impl VulkanDevice {
    /// Takes from `plan` the writes of `submission` the host can apply in place, given the
    /// latest submission known to have completed.
    pub(super) fn take_direct_writes<'a>(
        &self,
        submission: &'a OrderedSubmission,
        plan: &mut AccessPlan,
        latest_completed: Option<SubmissionId>,
    ) -> Vec<DirectWrite<'a>> {
        let buffers = lock(&self.buffers);
        take_direct_writes(submission, plan, |handle| {
            buffers.get(handle).is_ok_and(|buffer| {
                let last = SubmissionId::new(buffer.last_submission.load(Ordering::Relaxed));
                buffer
                    .allocation
                    .as_ref()
                    .is_some_and(|allocation| allocation.host_visible())
                    && submission_completed(last, latest_completed)
            })
        })
    }

    /// Copies each write into its buffer's memory. vkQueueSubmit makes every earlier host write
    /// visible to the commands it submits, so the writes need no barrier.
    pub(super) fn write_directly(&self, writes: &[DirectWrite<'_>]) -> RhiResult<()> {
        let buffers = lock(&self.buffers);
        for write in writes {
            let allocation = buffers
                .get(write.buffer)?
                .allocation
                .as_ref()
                .expect("buffer allocation is bound");
            let offset =
                usize::try_from(write.offset).map_err(|_| RhiError::ResourceExhausted {
                    reason: "Vulkan buffer write offset exceeds the host address range".to_string(),
                })?;
            // SAFETY: every submission that used the buffer has completed, no earlier command of
            // this submission touches the written range, and api_gate keeps any other submission
            // from using the buffer before this one is submitted. A readback copies the buffer
            // only under api_gate too, so it sees all of this write or none of it.
            unsafe { allocation.map()? }.write(offset, write.data)?;
            self.owner
                .transfers
                .direct_buffer_write(write.data.len() as u64);
        }
        Ok(())
    }

    /// Marks `buffer` as used by a submission that never completes.
    #[cfg(test)]
    pub fn hold_in_flight(&self, buffer: acacia_rhi::BufferHandle) {
        lock(&self.buffers)
            .get(buffer)
            .expect("the held buffer is alive")
            .last_submission
            .store(u64::MAX, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/direct_writes/mod.rs"]
mod tests;
