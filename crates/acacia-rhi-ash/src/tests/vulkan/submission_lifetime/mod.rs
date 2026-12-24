use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, FrameOperation, GraphicsFeatures, MemoryIntent,
    ObjectHandle, OrderedSubmission, PollMode, RhiDevice, TransferCommand, TransferPacket,
};

use super::{MAX_POOLED_COMMAND_POOLS, RecordingResources};
use crate::vulkan::live_device::live_adapter;

struct DropFlag(Arc<AtomicBool>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn retain_external_keeps_guard_alive_until_retire() {
    let dropped = Arc::new(AtomicBool::new(false));
    let mut resources = RecordingResources::default();
    let guard = Arc::new(DropFlag(Arc::clone(&dropped)));
    resources.retain_external(guard);
    assert!(!dropped.load(Ordering::Acquire));

    let staging = resources.retire();
    assert!(staging.is_empty());
    assert!(dropped.load(Ordering::Acquire));
}

#[test]
fn live_command_pool_ring_reuses_and_resets_pools_across_pipelined_submissions() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let source = device
        .create_buffer(&BufferDescriptor {
            label: Some("pool ring source".into()),
            size: 16,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let destination = device
        .create_buffer(&BufferDescriptor {
            label: Some("pool ring destination".into()),
            size: 16,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();

    let mut previous = None;
    for step in 1u8..=6 {
        let payload = vec![step; 16];
        let submitted = device
            .submit(OrderedSubmission {
                label: None,
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![
                            TransferCommand::WriteBuffer {
                                buffer: source,
                                offset: 0,
                                data: payload.clone().into(),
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
            })
            .unwrap();
        if let Some(wait) = previous {
            device.poll(PollMode::WaitFor(wait)).unwrap();
        }
        previous = Some(submitted);
        if step == 6 {
            let mut future = device.read_buffer(BufferReadback {
                buffer: destination,
                range: 0..16,
                after: submitted,
            });
            let mut context = Context::from_waker(Waker::noop());
            let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
                panic!("Vulkan readback completes in one poll");
            };
            assert_eq!(bytes.unwrap(), payload);
        }
    }
    assert!(
        device.command_pools.created_count() <= 2,
        "expected at most 2 command pools for 2 in-flight submissions, got {}",
        device.command_pools.created_count()
    );
    device.destroy(ObjectHandle::Buffer(source)).unwrap();
    device.destroy(ObjectHandle::Buffer(destination)).unwrap();
}

#[test]
fn live_command_pool_ring_caps_retained_pools() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let mut pools = Vec::new();
    for _ in 0..=MAX_POOLED_COMMAND_POOLS {
        pools.push(
            device
                .command_pools
                .acquire(&device.owner, device.owner.queue_family_index())
                .unwrap(),
        );
    }
    for pool in pools {
        device.command_pools.recycle(pool);
    }
    assert_eq!(device.command_pools.pooled_count(), MAX_POOLED_COMMAND_POOLS);
}
