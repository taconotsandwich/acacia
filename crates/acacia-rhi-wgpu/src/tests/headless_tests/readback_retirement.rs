use std::sync::{Arc, atomic::Ordering};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation, MemoryIntent,
    ObjectHandle, OrderedSubmission, PollMode, RhiDevice, RhiError, SubmissionId, TransferCommand, TransferPacket,
};

use crate::device::WgpuDevice;

use super::block_on;

pub(super) fn qualify(device: &Arc<dyn RhiDevice>) {
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let mut retained = Vec::new();
    let mut last_submission = None;
    for sequence in 0..16u32 {
        let expected: Vec<u8> = [0x51a6_0001, sequence, !sequence, 0x51a6_0002]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let source = create_buffer(device, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
        let staging = create_buffer(device, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
        let submission = device
            .submit(OrderedSubmission {
                label: Some("readback retirement copy".into()),
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![
                            TransferCommand::WriteBuffer {
                                buffer: source,
                                offset: 0,
                                data: expected.clone().into(),
                            },
                            TransferCommand::CopyBufferToBuffer {
                                source,
                                source_offset: 0,
                                destination: staging,
                                destination_offset: 0,
                                size: 16,
                            },
                        ],
                    })],
                }],
            })
            .expect("submit the actual guarded copy");
        // The submitted commands retain the native source until completion.
        // No subsequent submit or native poll has driven this callback yet.
        assert!(native.completed_submission.load(Ordering::Acquire) < submission.value());
        device.destroy(ObjectHandle::Buffer(source)).unwrap();
        assert!(native.buffers.lock().get(source).is_err());
        assert!(has_pending_source(native, submission));

        let request = BufferReadback {
            buffer: staging,
            range: 0..16,
            after: submission,
        };
        if sequence == 0 {
            qualify_cancel_and_error(device, native, &request);
            assert!(has_pending_source(native, submission));
        }
        if sequence == 1 {
            qualify_nonblocking_poll_and_concurrent_device_calls(device, native, &request, &expected);
            assert!(native.active_readbacks.lock().is_empty());
        }
        let bytes = block_on(device.read_buffer(request.clone())).expect("map submitted copy");
        assert_eq!(bytes, expected, "the source survives until its GPU copy completes");
        assert_eq!(native.completed_submission.load(Ordering::Acquire), submission.value());
        assert!(native.active_readbacks.lock().is_empty());

        // Remapping after the completion callback must work even when its native
        // submission index has already been retired by the first readback.
        assert_eq!(block_on(device.read_buffer(request)).unwrap(), expected);
        device.destroy(ObjectHandle::Buffer(staging)).unwrap();
        retained.push((
            native.submissions.lock().native_indices.len(),
            native.deferred.lock().len(),
        ));
        last_submission = Some(submission);
    }
    assert!(
        retained.iter().all(|entry| *entry == (0, 0)),
        "16 byte-verified readbacks and completion callbacks retained (indices, objects): {retained:?}"
    );
    let last_submission = last_submission.unwrap();
    assert_eq!(
        device
            .poll(PollMode::WaitFor(last_submission))
            .unwrap()
            .latest_completed,
        Some(last_submission),
        "an already completed submission remains waitable after retirement"
    );
    qualify_map_waits_for_later_inflight_after_submission(device, native);
    assert!(native.active_readbacks.lock().is_empty());
}

fn create_buffer(device: &Arc<dyn RhiDevice>, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("readback retirement data".into()),
            size: 16,
            usage,
            memory: if usage.contains(BufferUsages::MAP_READ) {
                MemoryIntent::CpuReadback
            } else {
                MemoryIntent::GpuOnly
            },
        })
        .unwrap()
}

fn has_pending_source(device: &WgpuDevice, submission: SubmissionId) -> bool {
    device
        .deferred
        .lock()
        .iter()
        .any(|object| object.retire_after == Some(submission))
}

fn qualify_cancel_and_error(device: &Arc<dyn RhiDevice>, native: &WgpuDevice, request: &BufferReadback) {
    let canceled = device.map_buffer(request.clone(), Box::new(|_| panic!("unpolled visitor")));
    assert!(native.active_readbacks.lock().contains(&request.buffer.value()));
    let duplicate = block_on(device.map_buffer(
        request.clone(),
        Box::new(|_| panic!("a duplicate reservation must not map")),
    ));
    assert!(matches!(duplicate, Err(RhiError::InvalidDescriptor { .. })));
    assert!(native.active_readbacks.lock().contains(&request.buffer.value()));
    drop(canceled);
    assert!(native.active_readbacks.lock().is_empty());
    assert!(native.completed_submission.load(Ordering::Acquire) < request.after.value());

    let mut invalid = request.clone();
    invalid.range.start = 1;
    let invalid = block_on(device.map_buffer(invalid, Box::new(|_| panic!("invalid range"))));
    assert!(matches!(invalid, Err(RhiError::InvalidDescriptor { .. })));
    assert!(native.active_readbacks.lock().is_empty());
}

fn qualify_nonblocking_poll_and_concurrent_device_calls(
    device: &Arc<dyn RhiDevice>,
    native: &WgpuDevice,
    request: &BufferReadback,
    expected: &[u8],
) {
    use std::{
        future::Future,
        pin::pin,
        sync::atomic::AtomicUsize,
        task::{Context, Poll, Wake, Waker},
    };

    struct CountingWake {
        wakes: AtomicUsize,
        thread: std::thread::Thread,
    }

    impl Wake for CountingWake {
        fn wake(self: Arc<Self>) {
            self.wakes.fetch_add(1, Ordering::AcqRel);
            self.thread.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.wakes.fetch_add(1, Ordering::AcqRel);
            self.thread.unpark();
        }
    }

    let state = Arc::new(CountingWake {
        wakes: AtomicUsize::new(0),
        thread: std::thread::current(),
    });
    let waker = Waker::from(Arc::clone(&state));
    let mut context = Context::from_waker(&waker);
    let mut observed = Vec::new();
    {
        let mut future = pin!(device.map_buffer(
            request.clone(),
            Box::new(|bytes| {
                observed.extend_from_slice(bytes);
            }),
        ));
        let first = future.as_mut().poll(&mut context);
        // While the readback is pending (or right after an immediate completion),
        // api_gate must remain free for other threads using the device.
        let concurrent_device = Arc::clone(device);
        std::thread::spawn(move || {
            let extra = create_buffer(&concurrent_device, BufferUsages::COPY_DST);
            let _ = concurrent_device.poll(PollMode::Poll).unwrap();
            concurrent_device.destroy(ObjectHandle::Buffer(extra)).unwrap();
        })
        .join()
        .expect("concurrent device access must not deadlock behind map_buffer");

        match first {
            Poll::Pending => {
                loop {
                    match future.as_mut().poll(&mut context) {
                        Poll::Ready(result) => {
                            result.expect("async map_buffer succeeds");
                            break;
                        }
                        Poll::Pending => std::thread::park_timeout(std::time::Duration::from_millis(50)),
                    }
                }
                assert!(
                    state.wakes.load(Ordering::Acquire) >= 1,
                    "pending map_buffer must wake its registered waker upon completion"
                );
            }
            Poll::Ready(result) => result.expect("immediate map_buffer succeeds"),
        }
    }
    assert_eq!(observed, expected);
    assert!(native.active_readbacks.lock().is_empty());
}

const SPIN_SHADER_SOURCE: &str = r#"
@group(0) @binding(0)
var<storage, read_write> state: array<u32>;

@compute @workgroup_size(1)
fn spin() {
    let steps = state[1];
    var acc = state[0];
    for (var i: u32 = 0u; i < steps; i = i + 1u) {
        acc = acc * 1664525u + 1013904223u;
    }
    state[0] = acc;
}
"#;

fn qualify_map_waits_for_later_inflight_after_submission(device: &Arc<dyn RhiDevice>, native: &WgpuDevice) {
    use std::{
        future::Future,
        pin::pin,
        sync::atomic::AtomicBool,
        task::{Context, Poll, Wake, Waker},
    };

    use acacia_rhi::{
        ArtifactFormatId, BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
        BindGroupLifetime, BindingResource, BindingType, BufferBinding, BufferBindingType, ComputeCommand,
        ComputePassPacket, ComputePipelineDescriptor, ShaderAbiCore, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
        ShaderEntryPointId, ShaderStage, ShaderStages,
    };

    use crate::{WgpuBackendAbi, encode_wgpu_backend_abi};

    struct ThreadUnparkWake(std::thread::Thread);

    impl Wake for ThreadUnparkWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let early_expected: Vec<u8> = [0x1111_2222u32, 0x3333_4444, 0x5555_6666, 0x7777_8888]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let early_source = create_buffer(device, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
    let early_staging = create_buffer(device, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    let early_submission = device
        .submit(OrderedSubmission {
            label: Some("early buffer write".into()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![
                        TransferCommand::WriteBuffer {
                            buffer: early_source,
                            offset: 0,
                            data: early_expected.clone().into(),
                        },
                        TransferCommand::CopyBufferToBuffer {
                            source: early_source,
                            source_offset: 0,
                            destination: early_staging,
                            destination_offset: 0,
                            size: 16,
                        },
                    ],
                })],
            }],
        })
        .unwrap();
    device.destroy(ObjectHandle::Buffer(early_source)).unwrap();
    device.poll(PollMode::WaitFor(early_submission)).unwrap();
    assert_eq!(
        native.completed_submission.load(Ordering::Acquire),
        early_submission.value()
    );

    let spin_storage = create_buffer(
        device,
        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
    );
    let spin_staging = create_buffer(device, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    let deferred_probe = create_buffer(device, BufferUsages::COPY_DST);
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("spin layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: Some(16),
                },
                count: None,
            }],
        })
        .unwrap();
    let bind_group = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("spin bind group".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: spin_storage,
                    offset: 0,
                    size: Some(16),
                }),
            }],
            lifetime: BindGroupLifetime::Transient,
        })
        .unwrap();
    let entry_id = ShaderEntryPointId::new(0x5350_494e, 1).unwrap();
    let interface_digest = [0x42; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest,
            entry_points: vec![ShaderAbiEntry {
                id: entry_id,
                stage: ShaderStage::Compute,
                emitted_symbol: "spin".into(),
                extension: (),
            }],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    let shader = device
        .create_shader(&ShaderDescriptor {
            label: Some("spin compute shader".into()),
            package_digest: [0x52; 32],
            artifact_digest: [0x62; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: acacia_rhi::BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: SPIN_SHADER_SOURCE.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        })
        .unwrap();
    let pipeline = device
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("spin compute pipeline".into()),
            bind_group_layouts: vec![layout],
            immediate_data_size: 0,
            shader,
            entry_point: entry_id,
            constants: Vec::new(),
        })
        .unwrap();

    let seed = 0x1234_5678u32;
    let steps = 25_000_000u32;
    let spin_init: Vec<u8> = [seed, steps, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let later_submission = device
        .submit(OrderedSubmission {
            label: Some("later in-flight compute submission".into()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![
                    FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![TransferCommand::WriteBuffer {
                            buffer: spin_storage,
                            offset: 0,
                            data: spin_init.into(),
                        }],
                    }),
                    FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: vec![
                            ComputeCommand::SetPipeline(pipeline),
                            ComputeCommand::SetBindGroup {
                                index: 0,
                                bind_group,
                                dynamic_offsets: Vec::new(),
                            },
                            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
                        ],
                    }),
                    FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![TransferCommand::CopyBufferToBuffer {
                            source: spin_storage,
                            source_offset: 0,
                            destination: spin_staging,
                            destination_offset: 0,
                            size: 16,
                        }],
                    }),
                ],
            }],
        })
        .unwrap();
    device.destroy(ObjectHandle::Buffer(deferred_probe)).unwrap();

    let visited = AtomicBool::new(false);
    let mut observed = Vec::new();
    let waker = Waker::from(Arc::new(ThreadUnparkWake(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    {
        let mut future = pin!(device.map_buffer(
            BufferReadback {
                buffer: early_staging,
                range: 0..16,
                after: later_submission,
            },
            Box::new(|bytes| {
                visited.store(true, Ordering::Release);
                observed.extend_from_slice(bytes);
            }),
        ));
        let first = future.as_mut().poll(&mut context);
        assert!(
            matches!(first, Poll::Pending),
            "mapping a buffer last used in an earlier submission must remain Pending while request.after is running"
        );
        assert!(
            !visited.load(Ordering::Acquire),
            "visit must not run before request.after completes"
        );
        assert!(
            native.completed_submission.load(Ordering::Acquire) < later_submission.value(),
            "completed_submission must not jump to an unfinished request.after submission"
        );
        assert!(
            has_pending_source(native, later_submission),
            "deferred resources must remain alive while request.after is still running"
        );

        let progress = device.poll(PollMode::WaitFor(later_submission)).unwrap();
        assert_eq!(progress.latest_completed, Some(later_submission));
        assert_eq!(
            native.completed_submission.load(Ordering::Acquire),
            later_submission.value()
        );
        assert!(!has_pending_source(native, later_submission));

        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(result) => {
                    result.expect("map_buffer finishes once request.after completes");
                    break;
                }
                Poll::Pending => std::thread::park_timeout(std::time::Duration::from_millis(20)),
            }
        }
    }
    assert!(visited.load(Ordering::Acquire));
    assert_eq!(observed, early_expected);

    let mut expected_acc = seed;
    for _ in 0..steps {
        expected_acc = expected_acc.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    }
    let spin_bytes = block_on(device.read_buffer(BufferReadback {
        buffer: spin_staging,
        range: 0..16,
        after: later_submission,
    }))
    .unwrap();
    let actual_acc = u32::from_le_bytes(spin_bytes[0..4].try_into().unwrap());
    assert_eq!(actual_acc, expected_acc);

    device.destroy(ObjectHandle::ComputePipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
    device.destroy(ObjectHandle::BindGroup(bind_group)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(spin_storage)).unwrap();
    device.destroy(ObjectHandle::Buffer(spin_staging)).unwrap();
    device.destroy(ObjectHandle::Buffer(early_staging)).unwrap();
    let _ = device.poll(PollMode::Poll).unwrap();
}
