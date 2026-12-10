use std::{cmp::Ordering, sync::Arc};

use acacia_rhi::{
    CommandPosition, CommandSite, ComputeCommand, DirectWrite, FrameOperation, OrderedSubmission, RenderPassPacket,
    RhiResult, TransferCommand,
};
use ash::vk;

use super::{
    barriers::{BarrierBatch, BarrierSchedule, SharedReleases, render_operation_flags},
    compute::ComputeRecorder,
    device::VulkanDevice,
    error::backend_error,
    queries::reset_written_queries,
    render::RenderRecorder,
    staging::PackedWrites,
    submission_lifetime::{OwnedCommandPool, RecordedSubmission, RecordingResources},
    transfer::TransferRecorder,
    video_sync::{VideoFrameSync, queue_family_acquire_source, video_acquire_barrier, video_sample_stages},
};

struct PositionedCommand<'a> {
    position: CommandPosition,
    command: SubmissionCommand<'a>,
}

#[derive(Clone, Copy)]
enum SubmissionCommand<'a> {
    Transfer(&'a TransferCommand<'a>),
    Compute {
        operation: usize,
        command: &'a ComputeCommand,
    },
    Render(&'a RenderPassPacket),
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
    direct: &[DirectWrite<'_>],
    video_syncs: &[VideoFrameSync],
) -> RhiResult<RecordedSubmission> {
    let mut commands = positioned_commands(submission);
    // The host applies these writes itself, so they record nothing and take no staging.
    commands.retain(|command| !direct.iter().any(|write| write.position == command.position));
    let render_operations = render_operation_flags(submission);
    let barrier_positions: Vec<_> = schedule
        .batches
        .iter()
        .map(|batch| barrier_recording_position(batch.position, render_operations[batch.position.operation]))
        .collect();
    let command_positions: Vec<_> = commands.iter().map(|command| command.position).collect();
    let command_pool = OwnedCommandPool::new(Arc::clone(&device.owner), device.owner.queue_family_index())?;
    let command_buffer = command_pool.allocate_primary()?;
    let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: command_buffer is a fresh primary buffer from the live, externally synchronized
    // per-submission pool and begin_info contains no dangling pointers.
    unsafe { device.owner.raw().begin_command_buffer(command_buffer, &begin_info) }
        .map_err(|error| backend_error("failed to begin Vulkan command buffer", error))?;

    let mut resources = RecordingResources::default();
    for sync in video_syncs {
        if let Some(owner) = &sync.semaphore_owner {
            resources.retain_external(Arc::clone(owner));
        }
        let render_family = device.owner.queue_family_index();
        if let Some(src_family) = queue_family_acquire_source(sync.src_queue_family, render_family) {
            let image = resources.retain_texture(device, sync.texture)?;
            let barrier = video_acquire_barrier(image.value, src_family, render_family);
            // SAFETY: command_buffer is recording, image belongs to the retained
            // NativeTexture, and src_family released the color range in TRANSFER_DST_OPTIMAL.
            unsafe {
                device.owner.raw().cmd_pipeline_barrier(
                    command_buffer,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    video_sample_stages(),
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier],
                );
            }
        }
    }
    reset_written_queries(
        device,
        command_buffer,
        commands.iter().filter_map(|command| match command.command {
            SubmissionCommand::Transfer(command) => Some(command),
            SubmissionCommand::Compute { .. } | SubmissionCommand::Render(_) => None,
        }),
        &mut resources,
    )?;
    let mut writes = PackedWrites::reserve(
        &device.staging,
        &device.owner,
        commands.iter().filter_map(|command| match command.command {
            SubmissionCommand::Transfer(TransferCommand::WriteBuffer { data, .. }) => Some(data.len()),
            _ => None,
        }),
    )?;
    let mut compute = ComputeRecorder::new(device, command_buffer);
    for event in PositionStream::new(&barrier_positions, &command_positions) {
        match event {
            StreamEvent::Barrier(index) => {
                record_barrier(device, command_buffer, &schedule.batches[index]);
            }
            StreamEvent::Command(index) => match commands[index].command {
                SubmissionCommand::Transfer(command) => {
                    TransferRecorder::new(device, command_buffer, &mut resources, &mut writes).record(command)?;
                }
                SubmissionCommand::Compute { operation, command } => {
                    compute.record(&mut resources, operation, command)?;
                }
                SubmissionCommand::Render(packet) => {
                    RenderRecorder::new(device, command_buffer, &mut resources).record(packet)?;
                }
            },
        }
    }
    if let Some(staging) = writes.into_staging() {
        resources.stage(staging);
    }
    record_shared_releases(device, command_buffer, &schedule.shared, &mut resources)?;
    for presentation in &schedule.presentations {
        resources.retain_texture(device, presentation.texture)?;
        // SAFETY: final transitions follow all rendering/copy commands; the texture is retained
        // until completion and the acquired frame remains owned under the serialized API gate.
        unsafe {
            device.owner.raw().cmd_pipeline_barrier(
                command_buffer,
                presentation.source_stages,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[presentation.image],
            );
        }
    }
    // SAFETY: recording began successfully, every referenced resource is retained, and no call
    // has invalidated command_buffer or its pool.
    unsafe { device.owner.raw().end_command_buffer(command_buffer) }
        .map_err(|error| backend_error("failed to end Vulkan command buffer", error))?;
    Ok(RecordedSubmission::new(command_pool, command_buffer, resources))
}

fn positioned_commands<'a>(submission: &'a OrderedSubmission<'a>) -> Vec<PositionedCommand<'a>> {
    let mut commands = Vec::new();
    let mut operation = 0;
    for packet in &submission.packets {
        for frame_operation in &packet.operations {
            match frame_operation {
                FrameOperation::Transfer(transfer) => {
                    commands.extend(transfer.commands.iter().enumerate().map(|(command_index, command)| {
                        PositionedCommand {
                            position: CommandPosition {
                                operation,
                                site: CommandSite::Command(command_index),
                            },
                            command: SubmissionCommand::Transfer(command),
                        }
                    }));
                }
                FrameOperation::Compute(compute) => {
                    commands.extend(compute.commands.iter().enumerate().map(|(command_index, command)| {
                        PositionedCommand {
                            position: CommandPosition {
                                operation,
                                site: CommandSite::Command(command_index),
                            },
                            command: SubmissionCommand::Compute { operation, command },
                        }
                    }));
                }
                FrameOperation::Render(render) => commands.push(PositionedCommand {
                    position: CommandPosition {
                        operation,
                        site: CommandSite::PassBegin,
                    },
                    command: SubmissionCommand::Render(render),
                }),
            }
            operation += 1;
        }
    }
    commands
}

pub(super) fn barrier_recording_position(position: CommandPosition, render_operation: bool) -> CommandPosition {
    if !render_operation {
        return position;
    }
    // Submission validation rejects the unsafe case where a batch orders two commands within this
    // pass. The remaining batches can be placed before dynamic rendering; this may make an external
    // producer wait sooner, but cannot move a barrier ahead of an in-pass command it must order.
    CommandPosition {
        operation: position.operation,
        site: CommandSite::PassBegin,
    }
}

fn record_barrier(device: &VulkanDevice, command_buffer: vk::CommandBuffer, batch: &BarrierBatch) {
    if !batch.acquires.is_empty() {
        // SAFETY: each acquire names a live shared image retained by the command that uses it,
        // and it precedes that first use as an ownership transfer must.
        unsafe {
            device.owner.raw().cmd_pipeline_barrier(
                command_buffer,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &batch.acquires,
            );
        }
    }
    if batch.buffers.is_empty() && batch.images.is_empty() {
        return;
    }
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

/// Returns the shared images this submission used to their resting layouts, then to the external
/// queue family, after its last command.
fn record_shared_releases(
    device: &VulkanDevice,
    command_buffer: vk::CommandBuffer,
    shared: &SharedReleases,
    resources: &mut RecordingResources,
) -> RhiResult<()> {
    for texture in &shared.textures {
        resources.retain_texture(device, *texture)?;
    }
    // SAFETY: every image is retained until the submission completes, the transitions follow all
    // of its commands, and each release follows its transition in a later barrier.
    unsafe {
        if !shared.transitions.is_empty() {
            device.owner.raw().cmd_pipeline_barrier(
                command_buffer,
                shared.transition_stages,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &shared.transitions,
            );
        }
        if !shared.releases.is_empty() {
            device.owner.raw().cmd_pipeline_barrier(
                command_buffer,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &shared.releases,
            );
        }
    }
    Ok(())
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
