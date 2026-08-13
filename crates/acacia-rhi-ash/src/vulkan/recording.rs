use std::{cmp::Ordering, sync::Arc};

use acacia_rhi::{
    CommandPosition, CommandSite, FrameOperation, OrderedSubmission, RhiError, RhiResult,
    TransferCommand,
};
use ash::vk;

use super::{
    barriers::{BarrierBatch, BarrierSchedule},
    device::VulkanDevice,
    error::backend_error,
    queries::reset_written_queries,
    submission_lifetime::{OwnedCommandPool, RecordedSubmission, RecordingResources},
    transfer::TransferRecorder,
};

struct PositionedTransfer<'a> {
    position: CommandPosition,
    command: &'a TransferCommand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StreamEvent {
    Barrier(usize),
    Command(usize),
}

pub(super) struct PositionStream<'a> {
    barriers: &'a [CommandPosition],
    commands: &'a [CommandPosition],
    barrier_index: usize,
    command_index: usize,
}

impl<'a> PositionStream<'a> {
    pub fn new(barriers: &'a [CommandPosition], commands: &'a [CommandPosition]) -> Self {
        Self {
            barriers,
            commands,
            barrier_index: 0,
            command_index: 0,
        }
    }
}

impl Iterator for PositionStream<'_> {
    type Item = StreamEvent;

    fn next(&mut self) -> Option<Self::Item> {
        match (
            self.barriers.get(self.barrier_index),
            self.commands.get(self.command_index),
        ) {
            (None, None) => None,
            (Some(_), None) => {
                let index = self.barrier_index;
                self.barrier_index += 1;
                Some(StreamEvent::Barrier(index))
            }
            (None, Some(_)) => {
                let index = self.command_index;
                self.command_index += 1;
                Some(StreamEvent::Command(index))
            }
            (Some(barrier), Some(command)) => {
                if compare_positions(*barrier, *command).is_le() {
                    let index = self.barrier_index;
                    self.barrier_index += 1;
                    Some(StreamEvent::Barrier(index))
                } else {
                    let index = self.command_index;
                    self.command_index += 1;
                    Some(StreamEvent::Command(index))
                }
            }
        }
    }
}

pub(super) fn record_submission(
    device: &VulkanDevice,
    submission: &OrderedSubmission,
    schedule: &BarrierSchedule,
) -> RhiResult<RecordedSubmission> {
    let commands = positioned_commands(submission)?;
    let barrier_positions: Vec<_> = schedule
        .batches
        .iter()
        .map(|batch| batch.position)
        .collect();
    let command_positions: Vec<_> = commands.iter().map(|command| command.position).collect();
    let command_pool =
        OwnedCommandPool::new(Arc::clone(&device.owner), device.owner.queue_family_index())?;
    let command_buffer = command_pool.allocate_primary()?;
    let begin_info =
        vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: command_buffer is a fresh primary buffer from the live, externally synchronized
    // per-submission pool and begin_info contains no dangling pointers.
    unsafe {
        device
            .owner
            .raw()
            .begin_command_buffer(command_buffer, &begin_info)
    }
    .map_err(|error| backend_error("failed to begin Vulkan command buffer", error))?;

    let mut resources = RecordingResources::default();
    reset_written_queries(
        device,
        command_buffer,
        commands.iter().map(|command| command.command),
        &mut resources,
    )?;
    {
        let mut transfer = TransferRecorder::new(device, command_buffer, &mut resources);
        for event in PositionStream::new(&barrier_positions, &command_positions) {
            match event {
                StreamEvent::Barrier(index) => {
                    record_barrier(device, command_buffer, &schedule.batches[index]);
                }
                StreamEvent::Command(index) => transfer.record(commands[index].command)?,
            }
        }
    }
    // SAFETY: recording began successfully, every referenced resource is retained, and no call
    // has invalidated command_buffer or its pool.
    unsafe { device.owner.raw().end_command_buffer(command_buffer) }
        .map_err(|error| backend_error("failed to end Vulkan command buffer", error))?;
    Ok(RecordedSubmission::new(
        command_pool,
        command_buffer,
        resources,
    ))
}

fn positioned_commands(submission: &OrderedSubmission) -> RhiResult<Vec<PositionedTransfer<'_>>> {
    let mut commands = Vec::new();
    let mut operation = 0;
    for packet in &submission.packets {
        for frame_operation in &packet.operations {
            let transfer = match frame_operation {
                FrameOperation::Transfer(transfer) => transfer,
                FrameOperation::Compute(_) => {
                    return Err(RhiError::Unsupported {
                        operation: "Vulkan compute submission",
                    });
                }
                FrameOperation::Render(_) => {
                    return Err(RhiError::Unsupported {
                        operation: "Vulkan render submission",
                    });
                }
            };
            commands.extend(transfer.commands.iter().enumerate().map(
                |(command_index, command)| PositionedTransfer {
                    position: CommandPosition {
                        operation,
                        site: CommandSite::Command(command_index),
                    },
                    command,
                },
            ));
            operation += 1;
        }
    }
    Ok(commands)
}

fn record_barrier(device: &VulkanDevice, command_buffer: vk::CommandBuffer, batch: &BarrierBatch) {
    // SAFETY: every barrier contains live native handles resolved while api_gate prevents resource
    // destruction, and source/destination stages are merged from the validated access plan.
    unsafe {
        device.owner.raw().cmd_pipeline_barrier(
            command_buffer,
            batch.source_stages,
            batch.destination_stages,
            vk::DependencyFlags::empty(),
            &[],
            &batch.buffers,
            &batch.images,
        );
    }
}

fn compare_positions(left: CommandPosition, right: CommandPosition) -> Ordering {
    left.operation
        .cmp(&right.operation)
        .then_with(|| site_key(left.site).cmp(&site_key(right.site)))
}

fn site_key(site: CommandSite) -> (u8, usize) {
    match site {
        CommandSite::PassBegin => (0, 0),
        CommandSite::Command(command) => (1, command),
        CommandSite::PassEnd => (2, 0),
    }
}
