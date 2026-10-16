use std::sync::atomic::Ordering;

use acacia_rhi::{
    AccessPlan, BufferHandle, BufferRange, CommandPosition, CommandSite, FrameOperation,
    OrderedSubmission, RhiError, RhiResult, SubmissionId, TransferCommand,
};

use super::{
    barriers::{overlaps, range_bounds},
    device::{lock, VulkanDevice},
    recording::compare_positions,
    submission::submission_completed,
};

/// A buffer write the host applies itself before the submission's commands run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DirectWrite<'a> {
    pub position: CommandPosition,
    pub buffer: BufferHandle,
    pub offset: u64,
    pub data: &'a [u8],
}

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
            // from using the buffer before this one is submitted.
            unsafe { allocation.map()? }.write(offset, write.data)?;
            self.owner
                .transfers
                .direct_buffer_write(write.data.len() as u64);
        }
        Ok(())
    }

    /// Marks `buffer` as used by a submission that never completes.
    #[cfg(test)]
    pub fn hold_in_flight(&self, buffer: BufferHandle) {
        lock(&self.buffers)
            .get(buffer)
            .expect("the held buffer is alive")
            .last_submission
            .store(u64::MAX, Ordering::Relaxed);
    }
}

/// Takes from `plan` the writes of `submission` that the host can apply in place: those to a
/// buffer `writable` accepts whose range no earlier command of the submission touches. Every
/// other write is staged, and the GPU copies it in submission order.
pub(super) fn take_direct_writes<'a>(
    submission: &'a OrderedSubmission,
    plan: &mut AccessPlan,
    mut writable: impl FnMut(BufferHandle) -> bool,
) -> Vec<DirectWrite<'a>> {
    let mut direct: Vec<DirectWrite<'a>> = Vec::new();
    for write in buffer_writes(submission) {
        if write.data.is_empty() || !writable(write.buffer) {
            continue;
        }
        let (start, end) = range_bounds(BufferRange {
            offset: write.offset,
            size: Some(write.data.len() as u64),
        });
        // Earlier direct writes land first in submission order too, so only GPU work counts.
        let touched = plan.buffers.iter().any(|access| {
            let (access_start, access_end) = range_bounds(access.range);
            access.buffer == write.buffer
                && compare_positions(access.position, write.position).is_lt()
                && overlaps(access_start, access_end, start, end)
                && !direct
                    .iter()
                    .any(|earlier| earlier.position == access.position)
        });
        if !touched {
            direct.push(write);
        }
    }
    // The GPU has nothing to order or retain for a write the host has already applied.
    plan.buffers
        .retain(|access| !direct.iter().any(|write| write.position == access.position));
    direct
}

fn buffer_writes(submission: &OrderedSubmission) -> impl Iterator<Item = DirectWrite<'_>> {
    submission
        .packets
        .iter()
        .flat_map(|packet| &packet.operations)
        .enumerate()
        .flat_map(|(operation, frame_operation)| {
            let commands = match frame_operation {
                FrameOperation::Transfer(transfer) => transfer.commands.as_slice(),
                FrameOperation::Compute(_) | FrameOperation::Render(_) => &[],
            };
            commands
                .iter()
                .enumerate()
                .filter_map(move |(command, transfer)| match transfer {
                    TransferCommand::WriteBuffer {
                        buffer,
                        offset,
                        data,
                    } => Some(DirectWrite {
                        position: CommandPosition {
                            operation,
                            site: CommandSite::Command(command),
                        },
                        buffer: *buffer,
                        offset: *offset,
                        data,
                    }),
                    _ => None,
                })
        })
}

#[cfg(test)]
#[path = "../tests/vulkan/direct_writes/mod.rs"]
mod tests;
