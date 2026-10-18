use std::sync::atomic::Ordering;

use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, BufferBinding, BufferBindingType, BufferDescriptor, BufferHandle,
    BufferUsages, CommandPacket, CommandPosition, CommandSite, ComputeCommand, ComputePassPacket,
    ComputePipelineDescriptor, FrameOperation, GraphicsFeatures, MemoryIntent, ObjectHandle,
    OrderedSubmission, PollMode, QuerySetHandle, RenderCommand, RenderPassDescriptor,
    RenderPassPacket, RhiDevice, RhiError, ShaderEntryPointId, ShaderStages, SubmissionId,
    TimestampWrites, TransferCommand, TransferPacket,
};

use super::{
    device::{lock, VulkanDevice},
    live_device::live_adapter,
    recording::{barrier_recording_position, PositionStream, StreamEvent},
    shaders::test_storage_compute_shader_descriptor,
    submission::{submission_completed, validate_supported, SubmissionIdCounter},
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

fn empty_render_pass() -> RenderPassPacket {
    RenderPassPacket {
        descriptor: RenderPassDescriptor {
            label: None,
            color_attachments: Vec::new(),
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
        commands: Vec::new(),
    }
}

#[test]
fn render_pass_barriers_are_hoisted_to_the_dynamic_rendering_boundary() {
    for site in [
        CommandSite::PassBegin,
        CommandSite::Command(4),
        CommandSite::PassEnd,
    ] {
        assert_eq!(
            barrier_recording_position(CommandPosition { operation: 3, site }, true),
            CommandPosition {
                operation: 3,
                site: CommandSite::PassBegin,
            }
        );
    }
    let compute_position = command_position(2, 5);
    assert_eq!(
        barrier_recording_position(compute_position, false),
        compute_position
    );
}

#[test]
fn query_free_compute_and_render_passes_pass_backend_support_validation() {
    let compute = FrameOperation::Compute(ComputePassPacket {
        label: None,
        timestamp_writes: None,
        commands: Vec::new(),
    });
    assert!(validate_supported(&submission(compute)).is_ok());
    assert!(validate_supported(&submission(FrameOperation::Render(empty_render_pass()))).is_ok());
}

#[test]
fn compute_pass_timestamp_writes_are_refused_by_name() {
    let operation = FrameOperation::Compute(ComputePassPacket {
        label: None,
        timestamp_writes: Some(TimestampWrites {
            query_set: QuerySetHandle::PLACEHOLDER,
            beginning_of_pass: Some(0),
            end_of_pass: Some(1),
        }),
        commands: Vec::new(),
    });

    assert_eq!(
        unsupported_operation(validate_supported(&submission(operation)).unwrap_err()),
        "Vulkan compute pass timestamp writes"
    );
}

#[test]
fn render_pass_timestamp_writes_are_refused_by_name() {
    let mut pass = empty_render_pass();
    pass.descriptor.timestamp_writes = Some(TimestampWrites {
        query_set: QuerySetHandle::PLACEHOLDER,
        beginning_of_pass: Some(0),
        end_of_pass: Some(1),
    });

    assert_eq!(
        unsupported_operation(
            validate_supported(&submission(FrameOperation::Render(pass))).unwrap_err()
        ),
        "Vulkan render pass timestamp writes"
    );
}

#[test]
fn render_pass_occlusion_query_sets_are_refused_by_name() {
    let mut pass = empty_render_pass();
    pass.descriptor.occlusion_query_set = Some(QuerySetHandle::PLACEHOLDER);

    assert_eq!(
        unsupported_operation(
            validate_supported(&submission(FrameOperation::Render(pass))).unwrap_err()
        ),
        "Vulkan render pass occlusion query set"
    );
}

#[test]
fn render_occlusion_query_commands_are_refused_by_name() {
    for (command, expected) in [
        (
            RenderCommand::BeginOcclusionQuery(0),
            "Vulkan render BeginOcclusionQuery",
        ),
        (
            RenderCommand::EndOcclusionQuery,
            "Vulkan render EndOcclusionQuery",
        ),
    ] {
        let mut pass = empty_render_pass();
        pass.commands.push(command);
        assert_eq!(
            unsupported_operation(
                validate_supported(&submission(FrameOperation::Render(pass))).unwrap_err()
            ),
            expected
        );
    }
}

#[test]
fn live_buffer_copy_submits_and_waits() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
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
                        data: vec![7; 16].into(),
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

/// A one-workgroup dispatch of the storage-writing shader with `buffer` bound,
/// and the objects to destroy once it has run.
fn storage_dispatch(
    device: &VulkanDevice,
    buffer: BufferHandle,
) -> (FrameOperation<'static>, Vec<ObjectHandle>) {
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: Some(4),
                },
                count: None,
            }],
        })
        .expect("the storage bind group layout is created");
    let group = device
        .create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: Some(4),
                }),
            }],
        })
        .expect("the storage bind group is created");
    let shader = device
        .create_shader(&test_storage_compute_shader_descriptor())
        .expect("the storage-writing shader is created");
    let pipeline = device
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("live storage dispatch".into()),
            bind_group_layouts: vec![layout],
            immediate_data_size: 0,
            shader,
            entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
            constants: Vec::new(),
        })
        .expect("the storage compute pipeline is created");
    let operation = FrameOperation::Compute(ComputePassPacket {
        label: Some("live storage dispatch".into()),
        timestamp_writes: None,
        commands: vec![
            ComputeCommand::SetPipeline(pipeline),
            ComputeCommand::SetBindGroup {
                index: 0,
                bind_group: group,
                dynamic_offsets: Vec::new(),
            },
            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
        ],
    });
    let objects = vec![
        ObjectHandle::ComputePipeline(pipeline),
        ObjectHandle::Shader(shader),
        ObjectHandle::BindGroup(group),
        ObjectHandle::BindGroupLayout(layout),
    ];
    (operation, objects)
}

#[test]
fn live_compute_dispatch_writes_a_storage_buffer_and_waits() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("live compute storage".into()),
            size: 4,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("the storage buffer is created");
    let (dispatch, objects) = storage_dispatch(&device, buffer);

    let id = device
        .submit(submission(dispatch))
        .expect("compute submission succeeds");
    let progress = device
        .poll(PollMode::WaitFor(id))
        .expect("waiting for the compute dispatch succeeds");
    assert_eq!(progress.latest_submitted, Some(id));
    assert_eq!(progress.latest_completed, Some(id));

    for object in objects {
        device.destroy(object).unwrap();
    }
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[test]
fn a_buffer_is_idle_once_its_last_submission_has_completed() {
    let id = SubmissionId::new;
    assert!(submission_completed(None, None));
    assert!(submission_completed(None, id(5)));
    assert!(!submission_completed(id(3), None));
    assert!(!submission_completed(id(3), id(2)));
    assert!(submission_completed(id(3), id(3)));
    assert!(submission_completed(id(3), id(4)));
}

fn tracked_buffer(device: &VulkanDevice, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("tracked buffer".into()),
            size: 16,
            usage,
            memory: MemoryIntent::CpuWriteOften,
        })
        .expect("the tracked buffer is created")
}

fn last_submission(device: &VulkanDevice, buffer: BufferHandle) -> u64 {
    lock(&device.buffers)
        .get(buffer)
        .expect("the tracked buffer is alive")
        .last_submission
        .load(Ordering::Relaxed)
}

fn write(buffer: BufferHandle) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset: 0,
        data: vec![9; 16].into(),
    }
}

/// A use of both buffers that, unlike a write the host may apply itself,
/// always runs on the GPU.
fn copy(source: BufferHandle, destination: BufferHandle) -> TransferCommand<'static> {
    TransferCommand::CopyBufferToBuffer {
        source,
        source_offset: 0,
        destination,
        destination_offset: 0,
        size: 16,
    }
}

#[test]
fn live_submissions_mark_every_buffer_they_use() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let written = tracked_buffer(&device, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
    let copied = tracked_buffer(&device, BufferUsages::COPY_DST);
    let bound = tracked_buffer(&device, BufferUsages::STORAGE);
    let untouched = tracked_buffer(&device, BufferUsages::COPY_DST);
    let (dispatch, objects) = storage_dispatch(&device, bound);
    let first = device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![
                    FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![write(written), copy(written, copied)],
                    }),
                    dispatch,
                ],
            }],
        })
        .unwrap();
    for buffer in [written, copied, bound] {
        assert_eq!(last_submission(&device, buffer), first.get());
    }
    assert_eq!(last_submission(&device, untouched), 0);

    let second = device
        .submit(submission(FrameOperation::Transfer(TransferPacket {
            label: None,
            commands: vec![copy(written, copied)],
        })))
        .unwrap();
    assert_eq!(last_submission(&device, written), second.get());
    assert_eq!(last_submission(&device, copied), second.get());
    assert_eq!(last_submission(&device, bound), first.get());

    device.poll(PollMode::WaitFor(second)).unwrap();
    for buffer in [written, copied, bound, untouched] {
        assert!(device.buffer_idle(buffer).unwrap());
    }
    for object in objects {
        device.destroy(object).unwrap();
    }
    device.destroy(ObjectHandle::Buffer(written)).unwrap();
    assert!(device.buffer_idle(written).is_err());
}

#[test]
fn live_buffer_idle_retires_completed_submissions_without_a_poll() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let source = tracked_buffer(&device, BufferUsages::COPY_SRC);
    let buffer = tracked_buffer(&device, BufferUsages::COPY_DST);
    let id = device
        .submit(submission(FrameOperation::Transfer(TransferPacket {
            label: None,
            commands: vec![copy(source, buffer)],
        })))
        .unwrap();
    // SAFETY: no other thread uses this device. Waiting completes the submission but
    // leaves its retirement to the device.
    unsafe { device.owner.raw().device_wait_idle() }.unwrap();
    // Only a retired submission counts as completed, so this holds only if the
    // query retired it.
    assert!(device.buffer_idle(buffer).unwrap());
    assert_eq!(
        device.poll(PollMode::Poll).unwrap().latest_completed,
        Some(id)
    );
}
