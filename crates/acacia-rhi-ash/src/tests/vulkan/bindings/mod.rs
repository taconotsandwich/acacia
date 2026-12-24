use std::sync::Arc;

use acacia_rhi::{
    BindGroupLayoutEntry, BufferDescriptor, BufferUsages, GraphicsFeatures, MemoryIntent, ObjectHandle, ObjectKind,
    RhiDevice,
};

use super::super::device::lock;
use super::*;
use crate::vulkan::live_device::live_adapter;

#[test]
fn descriptor_types_and_pool_sizes_follow_logical_bindings() {
    let entries = [
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: None,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(4),
        },
        BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(2),
        },
    ];
    let sizes = descriptor_pool_sizes(&entries).unwrap();

    assert_eq!(
        descriptor_type(entries[0].ty),
        vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC
    );
    assert_eq!(sizes.len(), 2);
    assert!(
        sizes
            .iter()
            .any(|size| { size.ty == vk::DescriptorType::SAMPLED_IMAGE && size.descriptor_count == 6 })
    );
    assert_eq!(
        shader_stages(ShaderStages::VERTEX | ShaderStages::COMPUTE),
        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::COMPUTE
    );
}

#[test]
fn live_bind_group_retains_a_destroyed_buffer() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("binding buffer".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("binding layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    let group = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("binding group".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 0,
                    size: Some(64),
                }),
            }],
        })
        .unwrap();

    assert_eq!(Arc::strong_count(lock(&device.buffers).get(buffer).unwrap()), 2);
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    assert!(matches!(
        device.destroy(ObjectHandle::Buffer(buffer)),
        Err(RhiError::InvalidHandle {
            kind: ObjectKind::Buffer,
            ..
        })
    ));
    device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
}

#[test]
fn live_buffer_binding_with_nonzero_offset_uses_exact_size() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("offset binding buffer".into()),
            size: 512,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("offset binding layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    let group = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("offset binding group".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer,
                    offset: 256,
                    size: Some(64),
                }),
            }],
        })
        .expect("end - offset = 64 fits inside 512-byte buffer");

    let recorded_sizes = lock(&device.bind_groups)
        .get(group)
        .expect("bind group is live")
        .buffer_sizes
        .clone();
    assert_eq!(recorded_sizes.len(), 1);
    assert_eq!(recorded_sizes[0].sizes, vec![64]);

    device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[test]
fn live_bind_groups_share_a_pool_instead_of_one_pool_per_group() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("shared pool buffer".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("shared pool layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    let mut groups = Vec::new();
    for _ in 0..32 {
        groups.push(
            device
                .create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout,
                    entries: vec![BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::Buffer(BufferBinding {
                            buffer,
                            offset: 0,
                            size: Some(64),
                        }),
                    }],
                })
                .unwrap(),
        );
    }
    assert_eq!(device.descriptor_pools.pools_created(), 1);
    for group in groups {
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    }
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[test]
fn live_descriptor_ring_resets_transient_pools_without_growing() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("ring buffer".into()),
            size: 64,
            usage: BufferUsages::UNIFORM,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ring layout".into()),
            entries: vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(64),
                },
                count: None,
            }],
        })
        .unwrap();
    for _ in 0..8 {
        let group = device
            .create_bind_group(&BindGroupDescriptor {
                label: None,
                layout,
                entries: vec![BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer,
                        offset: 0,
                        size: Some(64),
                    }),
                }],
            })
            .unwrap();
        device.destroy(ObjectHandle::BindGroup(group)).unwrap();
        device.reap_completed_submissions().unwrap();
        device.descriptor_pools.advance_frame(&device.owner);
    }
    assert!(
        device.descriptor_pools.pools_created() <= DESCRIPTOR_RING_FRAMES,
        "expected at most {DESCRIPTOR_RING_FRAMES} pools, got {}",
        device.descriptor_pools.pools_created()
    );
    assert!(device.descriptor_pools.pool_resets() > 0);
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}

#[test]
fn live_persistent_bind_group_survives_transient_churn_and_batch_free() {
    use acacia_rhi::{
        BufferReadback, CommandPacket, ComputeCommand, ComputePassPacket, ComputePipelineDescriptor, FrameOperation,
        OrderedSubmission, PollMode, ShaderEntryPointId,
    };
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };

    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let storage = device
        .create_buffer(&BufferDescriptor {
            label: Some("persistent storage".into()),
            size: 4,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let readback = device
        .create_buffer(&BufferDescriptor {
            label: Some("persistent readback".into()),
            size: 4,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();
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
        .unwrap();
    let persistent = device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("persistent".into()),
            layout,
            entries: vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: storage,
                    offset: 0,
                    size: Some(4),
                }),
            }],
        })
        .unwrap();
    for _ in 0..6 {
        let transient = device
            .create_bind_group(&BindGroupDescriptor {
                label: Some("transient".into()),
                layout,
                entries: vec![BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: storage,
                        offset: 0,
                        size: Some(4),
                    }),
                }],
            })
            .unwrap();
        device.destroy(ObjectHandle::BindGroup(transient)).unwrap();
        device.descriptor_pools.advance_frame(&device.owner);
    }
    let shader = device
        .create_shader(&crate::vulkan::shaders::test_storage_compute_shader_descriptor())
        .unwrap();
    let pipeline = device
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: None,
            bind_group_layouts: vec![layout],
            immediate_data_size: 0,
            shader,
            entry_point: ShaderEntryPointId::new(1, 1).unwrap(),
            constants: Vec::new(),
        })
        .unwrap();
    let submitted = device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![
                    FrameOperation::Compute(ComputePassPacket {
                        label: None,
                        timestamp_writes: None,
                        commands: vec![
                            ComputeCommand::SetPipeline(pipeline),
                            ComputeCommand::SetBindGroup {
                                index: 0,
                                bind_group: persistent,
                                dynamic_offsets: Vec::new(),
                            },
                            ComputeCommand::DispatchWorkgroups([1, 1, 1]),
                        ],
                    }),
                    FrameOperation::Transfer(acacia_rhi::TransferPacket {
                        label: None,
                        commands: vec![acacia_rhi::TransferCommand::CopyBufferToBuffer {
                            source: storage,
                            source_offset: 0,
                            destination: readback,
                            destination_offset: 0,
                            size: 4,
                        }],
                    }),
                ],
            }],
        })
        .unwrap();
    device.poll(PollMode::WaitFor(submitted)).unwrap();
    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..4,
        after: submitted,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in one poll");
    };
    assert_eq!(bytes.unwrap().len(), 4);
    drop(future);
    device.destroy(ObjectHandle::ComputePipeline(pipeline)).unwrap();
    device.destroy(ObjectHandle::Shader(shader)).unwrap();
    device.destroy(ObjectHandle::BindGroup(persistent)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
    device.destroy(ObjectHandle::Buffer(storage)).unwrap();
    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
}

#[test]
fn live_empty_bind_group_layout_allocates_from_shared_pool() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let layout = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("empty".into()),
            entries: Vec::new(),
        })
        .unwrap();
    let group = device
        .create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: Vec::new(),
        })
        .unwrap();
    device.destroy(ObjectHandle::BindGroup(group)).unwrap();
    device.destroy(ObjectHandle::BindGroupLayout(layout)).unwrap();
}
