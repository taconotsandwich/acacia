use std::{
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, Extent3d, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, PollMode, RhiDevice, RhiError, SubmissionId,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor, TransferCommand,
    TransferPacket,
};
use ash::vk;

use super::{AllocationError, MIB, Resource, allocate_by_preference, allocation_error, largest_block, whole_atoms};
use crate::vulkan::{
    device::{VulkanDevice, lock},
    live_device::live_adapter,
    memory_fixtures::whole_vram_mapped,
};

#[test]
fn only_exhaustion_probes_for_loss() {
    let error = allocation_error("allocate", AllocationError::FailedToMap("refused".into()), || {
        panic!("unrelated failures must not wait")
    });
    assert!(matches!(error, RhiError::Backend { .. }));
    for probe in [
        Ok(()),
        Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY),
        Err(vk::Result::ERROR_UNKNOWN),
    ] {
        for (failure, message) in [
            (AllocationError::OutOfMemory, "allocate: Out of memory"),
            (
                AllocationError::Internal("too many objects".into()),
                "allocate: Internal error: too many objects",
            ),
        ] {
            let RhiError::ResourceExhausted { reason } = allocation_error("allocate", failure, || probe) else {
                panic!("the original failure survives");
            };
            assert_eq!(reason, message);
        }
    }
}

#[test]
fn confirmed_device_loss_prevents_transient_retry() {
    for failure in [AllocationError::OutOfMemory, AllocationError::Internal("lost".into())] {
        let mut probes = 0;
        let error = allocation_error("allocate", failure, || {
            probes += 1;
            Err(vk::Result::ERROR_DEVICE_LOST)
        });
        assert_eq!(probes, 1);
        assert!(matches!(error, RhiError::DeviceLost { .. }));
        assert!(!crate::vulkan::resources::should_retry_transient(&error));
    }
}

#[test]
fn allocation_starts_with_the_type_the_policy_prefers() {
    let properties = vk::PhysicalDeviceMemoryProperties::default()
        .memory_types(&[
            vk::MemoryType {
                property_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                heap_index: 0,
            },
            vk::MemoryType {
                property_flags: vk::MemoryPropertyFlags::HOST_VISIBLE,
                heap_index: 0,
            },
        ])
        .memory_heaps(&[vk::MemoryHeap {
            size: 4096,
            flags: vk::MemoryHeapFlags::DEVICE_LOCAL,
        }]);
    let requirements = vk::MemoryRequirements {
        size: 64,
        alignment: 16,
        memory_type_bits: 3,
    };
    let chosen = |intent, resource| {
        allocate_by_preference(&properties, requirements, intent, resource, false, Ok)
            .unwrap()
            .unwrap()
    };
    // Data written once stays in device memory; data rewritten or read back
    // goes to memory the host reaches, without requiring it.
    for (intent, buffer_type) in [
        (MemoryIntent::CpuWriteOnce, 0),
        (MemoryIntent::CpuWriteOften, 1),
        (MemoryIntent::CpuReadback, 1),
    ] {
        assert_eq!(chosen(intent, Resource::Buffer), buffer_type, "{intent:?}");
        assert_eq!(chosen(intent, Resource::MappedBuffer), 1, "{intent:?}");
    }
}

/// Allocates on the mapped-VRAM layout, failing the first `full` attempts with
/// `error`, and returns the result with the memory types tried in order.
fn allocate_with_full_heaps(
    resource: Resource,
    full: usize,
    error: fn() -> AllocationError,
) -> (Result<u32, AllocationError>, Vec<u32>) {
    let properties = whole_vram_mapped().properties;
    let requirements = vk::MemoryRequirements {
        size: 256,
        alignment: 16,
        memory_type_bits: 0b111_1111,
    };
    let mut tried = Vec::new();
    let result = allocate_by_preference(
        &properties,
        requirements,
        MemoryIntent::GpuOnly,
        resource,
        false,
        |index| {
            tried.push(index);
            if tried.len() > full { Ok(index) } else { Err(error()) }
        },
    )
    .unwrap();
    (result, tried)
}

#[test]
fn a_full_heap_moves_the_allocation_to_the_next_acceptable_type() {
    let (result, tried) = allocate_with_full_heaps(Resource::Buffer, 2, || AllocationError::OutOfMemory);
    assert_eq!(result.unwrap(), 3);
    assert_eq!(tried, [0, 1, 3]);
}

#[test]
fn allocation_reports_exhaustion_only_after_every_acceptable_type() {
    let (result, tried) = allocate_with_full_heaps(Resource::Buffer, usize::MAX, || AllocationError::OutOfMemory);
    assert!(matches!(result, Err(AllocationError::OutOfMemory)));
    assert_eq!(tried, [0, 1, 3, 4, 2, 5, 6]);

    // A mapped buffer never falls back to memory the host cannot map.
    let (result, tried) = allocate_with_full_heaps(Resource::MappedBuffer, usize::MAX, || AllocationError::OutOfMemory);
    assert!(matches!(result, Err(AllocationError::OutOfMemory)));
    assert_eq!(tried, [3, 4, 2, 5, 6]);
}

#[test]
fn only_exhaustion_moves_allocation_to_another_type() {
    let (result, tried) = allocate_with_full_heaps(Resource::Buffer, 1, || AllocationError::Internal("host".into()));
    assert!(matches!(result, Err(AllocationError::Internal(_))));
    assert_eq!(tried, [0]);
}

#[test]
fn shared_blocks_grow_to_an_eighth_of_the_smallest_heap() {
    let largest = |device_heap, host_heap| {
        let properties = vk::PhysicalDeviceMemoryProperties::default()
            .memory_types(&[
                vk::MemoryType {
                    property_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                    heap_index: 0,
                },
                vk::MemoryType {
                    property_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                    heap_index: 1,
                },
                vk::MemoryType {
                    property_flags: vk::MemoryPropertyFlags::HOST_VISIBLE,
                    heap_index: 2,
                },
            ])
            .memory_heaps(&[8192 * MIB, device_heap, host_heap].map(|size| vk::MemoryHeap {
                size,
                flags: vk::MemoryHeapFlags::empty(),
            }));
        [false, true].map(|host_visible| largest_block(&properties, host_visible) / MIB)
    };
    assert_eq!(largest(8192 * MIB, 256 * MIB), [256, 32]);
    assert_eq!(largest(1000 * MIB, 8192 * MIB), [124, 256]);
    assert_eq!(largest(MIB, 2048 * MIB), [4, 256]);
}

#[test]
fn flushed_ranges_cover_whole_atoms_within_the_allocation() {
    assert_eq!(whole_atoms(128, 128, 0, 128, 64), (128, 128));
    assert_eq!(whole_atoms(128, 128, 3, 10, 64), (128, 64));
    assert_eq!(whole_atoms(128, 128, 60, 8, 64), (128, 128));
    assert_eq!(whole_atoms(128, 128, 64, 1, 64), (192, 64));
    // The block of a resource's own ends mid-atom, and the range with it.
    assert_eq!(whole_atoms(0, 100, 70, 30, 64), (64, 36));
}

fn buffer(device: &VulkanDevice, size: u64) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap()
}

#[test]
fn live_allocations_map_only_when_their_memory_type_is_host_visible() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    for memory in [
        MemoryIntent::GpuOnly,
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
    ] {
        let handle = device
            .create_buffer(&BufferDescriptor {
                label: None,
                size: 256,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                memory,
            })
            .unwrap();
        let native = Arc::clone(lock(&device.buffers).get(handle).unwrap());
        let allocation = native.allocation.as_ref().unwrap();
        let placed = allocation.value().memory_properties();
        let host_visible = placed.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
        assert_eq!(allocation.host_visible(), host_visible, "{memory:?}");
        // SAFETY: the buffer has never been submitted.
        let mapped = unsafe { allocation.map() }.is_ok();
        assert_eq!(mapped, host_visible, "{memory:?}");
        drop(native);
        device.destroy(ObjectHandle::Buffer(handle)).unwrap();
    }
}

#[test]
fn live_shared_blocks_map_simultaneously_at_nonzero_offsets() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let handles: Vec<_> = (0..16).map(|_| buffer(&device, 513)).collect();
    let natives: Vec<_> = handles
        .iter()
        .map(|handle| Arc::clone(lock(&device.buffers).get(*handle).unwrap()))
        .collect();
    let stats = device.owner.memory_statistics();
    assert_eq!(stats.allocations, 16);
    assert!(stats.blocks < stats.allocations);
    assert!(stats.block_bytes >= stats.allocation_bytes);
    let first = natives[0].allocation.as_ref().unwrap();
    let second = natives
        .iter()
        .skip(1)
        .map(|buffer| buffer.allocation.as_ref().unwrap())
        .find(|allocation| allocation.memory() == first.memory())
        .unwrap();
    assert_ne!(first.value().offset(), second.value().offset());
    assert!(second.value().offset() > 0);
    // SAFETY: none of these buffers have been submitted, and each map guard owns a distinct range.
    let mut left = unsafe { first.map().unwrap() };
    // SAFETY: `second` has never been submitted to the GPU, so there is no pending device access to
    // synchronize with, and it is a different allocation at a distinct offset in the shared block,
    // so `right` never aliases `left`'s mapped range.
    let mut right = unsafe { second.map().unwrap() };
    left.write(0, &[0x19; 513]).unwrap();
    right.write(0, &[0xb7; 513]).unwrap();
    right.write(3, &[0x42; 507]).unwrap();
    assert_eq!(left.read(0, 513).unwrap(), vec![0x19; 513]);
    assert_eq!(right.read(3, 507).unwrap(), vec![0x42; 507]);
    assert_eq!(right.read(0, 3).unwrap(), vec![0xb7; 3]);
    drop(left);
    assert_eq!(right.read(510, 3).unwrap(), vec![0xb7; 3]);
    drop(right);
    assert_eq!(
        // SAFETY: `first` has still never been submitted, so there is no GPU access to
        // synchronize with, and both earlier guards were dropped.
        unsafe { first.map().unwrap() }.read(0, 513).unwrap(),
        vec![0x19; 513]
    );
    drop(natives);
    for handle in handles {
        device.destroy(ObjectHandle::Buffer(handle)).unwrap();
    }
    assert_eq!(device.owner.memory_statistics().allocations, 0);
}

/// Makes the next writes to `buffers` stage, as they do while a submission still uses them.
fn hold_in_flight(device: &VulkanDevice, buffers: &[BufferHandle]) {
    for buffer in buffers {
        device.hold_in_flight(*buffer);
    }
}

fn writes(buffers: &[BufferHandle]) -> OrderedSubmission<'static> {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands: buffers
                    .iter()
                    .enumerate()
                    .map(|(index, buffer)| TransferCommand::WriteBuffer {
                        buffer: *buffer,
                        offset: 0,
                        data: vec![index as u8 + 7; 512].into(),
                    })
                    .collect(),
            })],
        }],
    }
}

#[test]
fn live_submissions_retain_allocations_until_fence_retirement() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffers = [buffer(&device, 512), buffer(&device, 512)];
    hold_in_flight(&device, &buffers);
    let after = device.submit(writes(&buffers)).unwrap();
    // Both buffers, and the one staging buffer their writes are packed into.
    assert_eq!(device.owner.memory_statistics().allocations, 3);
    for handle in buffers {
        device.destroy(ObjectHandle::Buffer(handle)).unwrap();
    }
    assert_eq!(device.owner.memory_statistics().allocations, 3);
    device.poll(PollMode::WaitFor(after)).unwrap();
    // Only the staging buffer, now pooled for the next submission.
    assert_eq!(device.owner.memory_statistics().allocations, 1);
}

fn write_submission(writes: &[(BufferHandle, Vec<u8>)]) -> OrderedSubmission<'static> {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands: writes
                    .iter()
                    .map(|(buffer, data)| TransferCommand::WriteBuffer {
                        buffer: *buffer,
                        offset: 0,
                        data: data.clone().into(),
                    })
                    .collect(),
            })],
        }],
    }
}

fn read_back(device: &VulkanDevice, buffer: BufferHandle, after: SubmissionId) -> Vec<u8> {
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 0..512,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(result) = future.as_mut().poll(&mut context) else {
        panic!("synchronous readback");
    };
    result.unwrap()
}

#[test]
fn live_completed_submissions_hand_their_staging_to_the_next_one() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffers = [buffer(&device, 512), buffer(&device, 512)];
    let before = device.owner.transfers.snapshot();
    hold_in_flight(&device, &buffers);
    let first = device
        .submit(write_submission(&[
            (buffers[0], vec![1; 512]),
            (buffers[1], vec![2; 508]),
        ]))
        .unwrap();
    let packed = device.owner.transfers.snapshot().since(before);
    assert_eq!(packed.staged_buffer_writes, 2);
    assert_eq!(packed.staging_allocations, 1);
    device.poll(PollMode::WaitFor(first)).unwrap();
    hold_in_flight(&device, &buffers);
    let second = device
        .submit(write_submission(&[
            (buffers[1], vec![4; 512]),
            (buffers[0], vec![3; 512]),
        ]))
        .unwrap();
    let reused = device.owner.transfers.snapshot().since(before);
    assert_eq!(reused.staged_buffer_writes, 4);
    assert_eq!(reused.staging_allocations, 1);
    assert_eq!(read_back(&device, buffers[0], second), vec![3; 512]);
    assert_eq!(read_back(&device, buffers[1], second), vec![4; 512]);
}

#[test]
fn live_submit_retires_completed_submissions_without_a_poll() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffers = [buffer(&device, 512)];
    for _ in 0..32 {
        hold_in_flight(&device, &buffers);
        device.submit(writes(&buffers)).unwrap();
        // SAFETY: no other thread uses this device. Waiting completes the submission but
        // leaves its retirement to the device.
        unsafe { device.owner.raw().device_wait_idle() }.unwrap();
        // The buffer, and the one staging buffer each submission takes over from the last.
        assert_eq!(device.owner.memory_statistics().allocations, 2);
    }
}

#[test]
fn live_pending_readback_keeps_its_suballocation_after_handle_destruction() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let buffers = [buffer(&device, 512), buffer(&device, 512)];
    let first = Arc::clone(lock(&device.buffers).get(buffers[0]).unwrap());
    let second = Arc::clone(lock(&device.buffers).get(buffers[1]).unwrap());
    let allocation = second.allocation.as_ref().unwrap();
    assert!(allocation.value().offset() > 0);
    assert_eq!(allocation.memory(), first.allocation.as_ref().unwrap().memory());
    drop((first, second));
    hold_in_flight(&device, &buffers);
    let after = device.submit(writes(&buffers)).unwrap();
    let mut future = device.read_buffer(BufferReadback {
        buffer: buffers[1],
        range: 3..509,
        after,
    });
    for handle in buffers {
        device.destroy(ObjectHandle::Buffer(handle)).unwrap();
    }
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(result) = future.as_mut().poll(&mut context) else {
        panic!("synchronous readback");
    };
    assert_eq!(result.unwrap(), vec![8; 506]);
    drop(future);
    // Only the pooled staging buffer outlives the submission.
    assert_eq!(device.owner.memory_statistics().allocations, 1);
}

#[test]
fn live_texture_views_and_device_shutdown_preserve_allocation_ownership() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let texture = device
        .create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: vec![],
        })
        .unwrap();
    let view = device
        .create_texture_view(texture, &TextureViewDescriptor::default())
        .unwrap();
    let retained = Arc::clone(lock(&device.texture_views).get(view).unwrap());
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    assert_eq!(device.owner.memory_statistics().allocations, 1);
    let weak = Arc::downgrade(&device.owner);
    let buffers = [buffer(&device, 512)];
    device.submit(writes(&buffers)).unwrap();
    drop(device);
    assert_eq!(weak.upgrade().unwrap().memory_statistics().allocations, 1);
    drop(retained);
    assert!(weak.upgrade().is_none());
}

#[test]
fn live_transient_attachment_allocation_uses_lazy_or_ordinary_fallback() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let texture = device
        .create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT,
            memory: MemoryIntent::TransientAttachment,
            view_formats: vec![],
        })
        .unwrap();
    assert_eq!(device.owner.memory_statistics().allocations, 1);
    device.destroy(ObjectHandle::Texture(texture)).unwrap();
    assert_eq!(device.owner.memory_statistics().allocations, 0);
}
