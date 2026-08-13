use std::sync::Arc;

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferUsages, CommandPacket, CommandPosition, CommandSite,
    ComputePassPacket, FrameOperation, GraphicsFeatures, MemoryIntent, ObjectHandle,
    OrderedSubmission, PollMode, QuerySetHandle, RenderPassDescriptor, RenderPassPacket, RhiDevice,
    RhiError, TransferCommand, TransferPacket,
};

use super::{
    device::VulkanDevice,
    instance::VulkanInstance,
    recording::{PositionStream, StreamEvent},
    submission::{validate_supported, SubmissionIdCounter},
};

fn command_position(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn submission(operation: FrameOperation) -> OrderedSubmission {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![operation],
        }],
    }
}

fn unsupported_operation(error: RhiError) -> &'static str {
    match error {
        RhiError::Unsupported { operation } => operation,
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn barriers_precede_matching_commands_and_survive_missing_commands() {
    let barriers = [command_position(0, 1), command_position(0, 2)];
    let commands = [command_position(0, 0), command_position(0, 2)];

    assert_eq!(
        PositionStream::new(&barriers, &commands).collect::<Vec<_>>(),
        vec![
            StreamEvent::Command(0),
            StreamEvent::Barrier(0),
            StreamEvent::Barrier(1),
            StreamEvent::Command(1),
        ]
    );
}

#[test]
fn submission_ids_start_at_one_and_increase_monotonically() {
    let mut counter = SubmissionIdCounter::default();

    for expected in 1..=3 {
        assert_eq!(counter.current().unwrap().get(), expected);
        counter.advance();
    }
}

#[test]
fn compute_submission_is_refused_by_name() {
    let operation = FrameOperation::Compute(ComputePassPacket {
        label: None,
        timestamp_writes: None,
        commands: Vec::new(),
    });
    let mut work = submission(FrameOperation::Transfer(TransferPacket {
        label: None,
        commands: Vec::new(),
    }));
    work.packets[0].operations.push(operation);

    assert_eq!(
        unsupported_operation(validate_supported(&work).unwrap_err()),
        "Vulkan compute submission"
    );
}

#[test]
fn render_submission_is_refused_by_name() {
    let operation = FrameOperation::Render(RenderPassPacket {
        descriptor: RenderPassDescriptor {
            label: None,
            color_attachments: Vec::new(),
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
        commands: Vec::new(),
    });

    assert_eq!(
        unsupported_operation(validate_supported(&submission(operation)).unwrap_err()),
        "Vulkan render submission"
    );
}

#[test]
fn resolve_query_set_is_refused_by_name() {
    let operation = FrameOperation::Transfer(TransferPacket {
        label: None,
        commands: vec![TransferCommand::ResolveQuerySet {
            query_set: QuerySetHandle::PLACEHOLDER,
            first_query: 0,
            query_count: 1,
            destination: BufferHandle::PLACEHOLDER,
            destination_offset: 0,
        }],
    });

    assert_eq!(
        unsupported_operation(validate_supported(&submission(operation)).unwrap_err()),
        "Vulkan transfer ResolveQuerySet"
    );
}

#[test]
fn write_timestamp_is_refused_by_name() {
    let operation = FrameOperation::Transfer(TransferPacket {
        label: None,
        commands: vec![TransferCommand::WriteTimestamp {
            query_set: QuerySetHandle::PLACEHOLDER,
            query_index: 0,
        }],
    });

    assert_eq!(
        unsupported_operation(validate_supported(&submission(operation)).unwrap_err()),
        "Vulkan transfer WriteTimestamp"
    );
}

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_buffer_copy_submits_and_waits() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    let device = VulkanDevice::new(
        Arc::clone(&instance),
        physical_device,
        adapter,
        GraphicsFeatures::empty(),
    )
    .expect("the Vulkan logical device is created");
    let source = device
        .create_buffer(&BufferDescriptor {
            label: Some("live transfer source".to_string()),
            size: 16,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("source buffer creation succeeds");
    let destination = device
        .create_buffer(&BufferDescriptor {
            label: Some("live transfer destination".to_string()),
            size: 16,
            usage: BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("destination buffer creation succeeds");
    let work = OrderedSubmission {
        label: Some("live Vulkan transfer".to_string()),
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands: vec![
                    TransferCommand::WriteBuffer {
                        buffer: source,
                        offset: 0,
                        data: vec![7; 16],
                    },
                    TransferCommand::CopyBufferToBuffer {
                        source,
                        source_offset: 0,
                        destination,
                        destination_offset: 0,
                        size: 16,
                    },
                ],
            })],
        }],
    };

    let id = device.submit(work).expect("transfer submission succeeds");
    let progress = device
        .poll(PollMode::WaitFor(id))
        .expect("waiting for the transfer succeeds");
    assert_eq!(progress.latest_submitted, Some(id));
    assert_eq!(progress.latest_completed, Some(id));
    device.destroy(ObjectHandle::Buffer(source)).unwrap();
    device.destroy(ObjectHandle::Buffer(destination)).unwrap();
}
