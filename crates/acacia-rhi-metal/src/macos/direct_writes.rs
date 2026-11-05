use std::ptr;

use acacia_rhi::{
    AccessPlan, DirectWrite, OrderedSubmission, RhiError, RhiResult, take_direct_writes,
};
use objc2_foundation::NSRange;
use objc2_metal::{MTLBuffer, MTLResource, MTLStorageMode};

use super::{device::MetalDevice, submission::submission_completed};

impl MetalDevice {
    /// Takes from `plan` the writes of `submission` the host can apply in place: those to idle
    /// buffers whose storage the host can reach.
    pub(crate) fn take_direct_writes<'a>(
        &self,
        submission: &'a OrderedSubmission,
        plan: &mut AccessPlan,
    ) -> Vec<DirectWrite<'a>> {
        let latest_completed = self.submissions.lock().latest_completed;
        let buffers = self.buffers.lock();
        take_direct_writes(submission, plan, |handle| {
            buffers.get(handle).is_ok_and(|buffer| {
                matches!(
                    buffer.value.storageMode(),
                    MTLStorageMode::Shared | MTLStorageMode::Managed
                ) && submission_completed(buffer.last_submission, latest_completed)
            })
        })
    }

    /// Copies each write into its buffer's storage. A command buffer sees every host write to
    /// shared storage made before it is committed; managed storage also needs the modified
    /// range named before the commit.
    pub(crate) fn write_directly(&self, writes: &[DirectWrite<'_>]) -> RhiResult<()> {
        let buffers = self.buffers.lock();
        for write in writes {
            let buffer = buffers.get(write.buffer)?;
            let range = usize::try_from(write.offset)
                .ok()
                .and_then(|offset| Some(offset..offset.checked_add(write.data.len())?))
                .filter(|range| range.end <= buffer.value.length())
                .ok_or_else(|| RhiError::InvalidDescriptor {
                    object: "buffer write",
                    reason: "the write runs past the end of its buffer".to_string(),
                })?;
            // SAFETY: the range lies inside the buffer, every submission that used the buffer has
            // completed, no earlier command of this submission touches the range, and api_gate
            // keeps any other submission from using the buffer before this one is committed.
            unsafe {
                ptr::copy_nonoverlapping(
                    write.data.as_ptr(),
                    buffer
                        .value
                        .contents()
                        .as_ptr()
                        .cast::<u8>()
                        .add(range.start),
                    write.data.len(),
                );
            }
            if buffer.value.storageMode() == MTLStorageMode::Managed {
                buffer
                    .value
                    .didModifyRange(NSRange::new(range.start, write.data.len()));
            }
            self.transfers.direct_buffer_write(write.data.len() as u64);
        }
        Ok(())
    }

    /// Marks `buffer` as used by a submission that never completes.
    #[cfg(test)]
    pub(crate) fn hold_in_flight(&self, buffer: acacia_rhi::BufferHandle) {
        self.buffers
            .lock()
            .get_mut(buffer)
            .expect("the held buffer is alive")
            .last_submission = acacia_rhi::SubmissionId::new(u64::MAX);
    }
}

#[cfg(test)]
#[path = "../tests/macos/direct_writes/mod.rs"]
mod tests;
