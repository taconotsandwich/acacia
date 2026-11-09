#[path = "allocation_driver.rs"]
mod driver;

use std::sync::Arc;

use acacia_rhi::{
    BufferDescriptor, BufferUsages, CommandPacket, Extent3d, FrameOperation, GraphicsFeatures,
    MemoryIntent, ObjectHandle, OrderedSubmission, RhiDevice, RhiError, TextureDescriptor,
    TextureDimension, TextureFormat, TextureUsages, TransferCommand, TransferPacket,
};
use ash::vk;

use super::{VulkanDevice, lock};
use crate::vulkan::{live_device::live_adapter, staging::StagingBuffer};
use driver::{Fault, state};

fn descriptor(size: u64) -> BufferDescriptor {
    BufferDescriptor {
        label: None,
        size,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        memory: MemoryIntent::CpuReadback,
    }
}

fn texture_descriptor() -> TextureDescriptor {
    TextureDescriptor {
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
    }
}

fn device(block_limit: Option<u32>) -> Option<VulkanDevice> {
    let mut device = live_adapter()?.open(GraphicsFeatures::empty())?;
    driver::install(&mut device, block_limit);
    Some(device)
}

#[test]
fn live_native_allocation_limit_counts_blocks_instead_of_resources() {
    let Some(device) = device(Some(1)) else {
        return;
    };
    let buffers: Vec<_> = (0..64)
        .map(|_| device.create_buffer(&descriptor(512)).unwrap())
        .collect();
    let stats = device.owner.memory_statistics().unwrap();
    assert_eq!((stats.blocks, stats.allocations), (1, 64));
    state(|s| {
        assert_eq!(s.allocation_calls, 1);
        assert_eq!(s.waits, 0);
    });
    let error = device
        .create_buffer(&descriptor(stats.block_bytes))
        .unwrap_err();
    assert!(matches!(error, RhiError::ResourceExhausted { .. }));
    assert_eq!(device.owner.memory_statistics().unwrap(), stats);
    state(|s| {
        assert_eq!(
            s.allocation_calls, 1,
            "VMA must reject before exceeding the native limit"
        );
        assert_eq!(s.buffers, 64);
        assert_eq!(s.waits, 1);
    });
    for buffer in buffers {
        device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    }
    drop(device);
    driver::assert_shutdown();
}

#[test]
fn live_failed_staging_allocation_bind_and_map_release_resources() {
    for fault in [Fault::Allocate, Fault::BindBuffer, Fault::Map] {
        let Some(device) = device(None) else {
            return;
        };
        state(|s| {
            s.fault = fault;
            s.error = vk::Result::ERROR_OUT_OF_DEVICE_MEMORY;
        });
        assert!(StagingBuffer::new(Arc::clone(&device.owner), 512).is_err());
        assert_eq!(device.owner.memory_statistics().unwrap().allocations, 0);
        state(|s| {
            assert!(s.fault_hits > 0);
            assert_eq!(s.buffers, 0);
            s.fault = Fault::None;
        });
        let waits = state(|s| s.waits);
        let staging = StagingBuffer::new(Arc::clone(&device.owner), 512).unwrap();
        staging.write(0, &[5; 512]).unwrap();
        assert_eq!(
            state(|s| s.waits),
            waits,
            "successful staging must never probe device idle"
        );
        drop(staging);
        assert_eq!(device.owner.memory_statistics().unwrap().allocations, 0);
        drop(device);
        driver::assert_shutdown();
    }
}

#[test]
fn live_normalized_allocation_loss_is_recovered_without_leaking_objects() {
    let Some(device) = device(None) else {
        return;
    };
    state(|s| {
        s.fault = Fault::Allocate;
        s.error = vk::Result::ERROR_DEVICE_LOST;
        s.confirmed_loss = true;
    });
    let error = device.create_texture(&texture_descriptor()).unwrap_err();
    assert!(matches!(error, RhiError::DeviceLost { .. }));
    assert!(!crate::vulkan::resources::should_retry_transient(&error));
    state(|s| {
        assert!(s.fault_hits > 0);
        assert_eq!(s.waits, 1);
        assert_eq!(s.images, 0);
    });
    assert_eq!(device.owner.memory_statistics().unwrap().allocations, 0);
    state(|s| {
        s.fault = Fault::None;
        s.confirmed_loss = false;
    });
    drop(device);
    driver::assert_shutdown();
}

#[test]
fn live_image_bind_failure_releases_the_allocation_and_image() {
    let Some(device) = device(None) else {
        return;
    };
    state(|s| {
        s.fault = Fault::BindImage;
        s.error = vk::Result::ERROR_DEVICE_LOST;
    });
    assert!(matches!(
        device.create_texture(&texture_descriptor()),
        Err(RhiError::DeviceLost { .. })
    ));
    state(|s| {
        assert_eq!(s.fault_hits, 1);
        assert_eq!(s.images, 0);
        assert_eq!(s.waits, 0);
    });
    assert_eq!(device.owner.memory_statistics().unwrap().allocations, 0);
    state(|s| s.fault = Fault::None);
    drop(device);
    driver::assert_shutdown();
}

#[test]
fn live_noncoherent_neighbors_and_failed_cache_operations_balance_mapping() {
    let Some(mut device) = device(None) else {
        return;
    };
    let Some(index) = device
        .owner
        .memory_properties
        .memory_types_as_slice()
        .iter()
        .position(|ty| {
            ty.property_flags
                .contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
                && !ty.property_flags.intersects(
                    vk::MemoryPropertyFlags::HOST_COHERENT
                        | vk::MemoryPropertyFlags::PROTECTED
                        | vk::MemoryPropertyFlags::DEVICE_COHERENT_AMD,
                )
        })
    else {
        eprintln!("skip: native noncoherent host-visible memory unavailable");
        return;
    };
    // Restrict the selector to one real noncoherent type for this test; VMA and Vulkan still see
    // the actual physical memory properties. This tests native cache operations even on UMA.
    let owner = Arc::get_mut(&mut device.owner).unwrap();
    for (other, ty) in owner.memory_properties.memory_types.iter_mut().enumerate() {
        if other != index {
            ty.property_flags |= vk::MemoryPropertyFlags::PROTECTED;
        }
    }
    let handles = [
        device.create_buffer(&descriptor(513)).unwrap(),
        device.create_buffer(&descriptor(513)).unwrap(),
    ];
    let first = Arc::clone(lock(&device.buffers).get(handles[0]).unwrap());
    let second = Arc::clone(lock(&device.buffers).get(handles[1]).unwrap());
    let left = first.allocation.as_ref().unwrap();
    let right = second.allocation.as_ref().unwrap();
    let info = right.info();
    assert_eq!(info.memory_type as usize, index);
    assert_eq!(info.device_memory, left.info().device_memory);
    assert!(info.offset > left.info().offset);
    let atom = device.owner.physical_limits.non_coherent_atom_size;
    assert_eq!(info.offset % atom, 0);
    // SAFETY: no GPU commands use these buffers, and guards borrow separate allocations.
    let mut left_map = unsafe { left.map().unwrap() };
    // SAFETY: `second` was only created, never submitted, so no GPU access to `right` needs
    // synchronizing; it is a separate allocation placed after `left`'s range in the same block, so
    // `right_map` does not alias `left_map`.
    let mut right_map = unsafe { right.map().unwrap() };
    left_map.write(0, &[11; 513]).unwrap();
    right_map.write(0, &[22; 513]).unwrap();
    left_map.write(3, &[99; 507]).unwrap();
    assert_eq!(right_map.read(0, 513).unwrap(), vec![22; 513]);
    assert_eq!(left_map.read(3, 507).unwrap(), vec![99; 507]);
    drop(left_map);
    assert_eq!(right_map.read(1, 511).unwrap(), vec![22; 511]);
    drop(right_map);
    for fault in [Fault::Flush, Fault::Invalidate] {
        state(|s| {
            s.fault = fault;
            s.error = vk::Result::ERROR_OUT_OF_HOST_MEMORY;
        });
        // SAFETY: still no GPU access. Dropping the guard after either error must balance its map.
        let mut mapped = unsafe { right.map().unwrap() };
        let result = if fault == Fault::Flush {
            mapped.write(3, &[4; 17])
        } else {
            mapped.read(3, 17).map(|_| ())
        };
        assert!(matches!(result, Err(RhiError::ResourceExhausted { .. })));
        drop(mapped);
        state(|s| s.fault = Fault::None);
        // SAFETY: The faulted guard was dropped on the line above, so this is the only live mapping
        // of `right`, and the buffer still has no GPU submission to synchronize with.
        let mut mapped = unsafe { right.map().unwrap() };
        mapped.write(3, &[8; 17]).unwrap();
        assert_eq!(mapped.read(3, 17).unwrap(), vec![8; 17]);
    }
    state(|s| {
        assert_eq!(s.fault_hits, 2);
        assert_eq!(s.waits, 0);
    });
    drop((first, second));
    for buffer in handles {
        device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
    }
    drop(device);
    driver::assert_shutdown();
}

#[test]
fn live_shutdown_frees_cached_blocks_before_the_logical_device() {
    let Some(device) = device(None) else {
        return;
    };
    let buffer = device.create_buffer(&descriptor(512)).unwrap();
    device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![TransferCommand::WriteBuffer {
                        buffer,
                        offset: 0,
                        data: vec![17; 512].into(),
                    }],
                })],
            }],
        })
        .unwrap();
    let stats = device.owner.memory_statistics().unwrap();
    state(|s| {
        assert_eq!(stats.blocks as usize, s.blocks.len());
        assert_eq!(s.waits, 0);
    });
    drop(device);
    driver::assert_shutdown();
}
