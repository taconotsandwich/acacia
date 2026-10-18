use crate::{BufferHandle, FrameOperation, OrderedSubmission, TransferCommand};

use super::{AccessPlan, BufferRange, CommandPosition, CommandSite};

/// A buffer write the host applies itself before the GPU runs the rest of its submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectWrite<'a> {
    pub position: CommandPosition,
    pub buffer: BufferHandle,
    pub offset: u64,
    pub data: &'a [u8],
}

/// Takes from `plan` the writes of `submission` that the host can apply in place: those to a
/// buffer `writable` accepts whose range no earlier command of the submission touches. Every
/// other write is staged, and the GPU copies it in submission order.
///
/// `writable` accepts a buffer only when the host can reach its memory and every submission
/// that used it has completed.
pub fn take_direct_writes<'a>(
    submission: &'a OrderedSubmission,
    plan: &mut AccessPlan,
    mut writable: impl FnMut(BufferHandle) -> bool,
) -> Vec<DirectWrite<'a>> {
    let mut direct: Vec<DirectWrite<'a>> = Vec::new();
    for write in buffer_writes(submission) {
        if write.data.is_empty() || !writable(write.buffer) {
            continue;
        }
        let (start, end) = bounds(BufferRange {
            offset: write.offset,
            size: Some(write.data.len() as u64),
        });
        // Earlier direct writes land first in submission order too, so only GPU work counts.
        let touched = plan.buffers.iter().any(|access| {
            let (access_start, access_end) = bounds(access.range);
            access.buffer == write.buffer
                && access.position < write.position
                && access_start < end
                && start < access_end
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

fn buffer_writes<'a>(
    submission: &'a OrderedSubmission<'a>,
) -> impl Iterator<Item = DirectWrite<'a>> {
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

/// The half-open byte range `range` covers; a range without a size runs to the buffer's end.
fn bounds(range: BufferRange) -> (u64, u64) {
    let end = range
        .size
        .map_or(u64::MAX, |size| range.offset.saturating_add(size));
    (range.offset, end)
}
