use std::{
    sync::atomic::Ordering,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    GraphicsFeatures, MemoryIntent, OrderedSubmission, PollMode, RhiDevice, TransferCommand,
    TransferPacket, TransferStatistics,
};

use crate::vulkan::{
    device::{lock, VulkanDevice},
    live_device::live_adapter,
};

fn write(buffer: BufferHandle, offset: u64, data: Vec<u8>) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset,
        data: data.into(),
    }
}

fn copy(source: BufferHandle, destination: BufferHandle, size: u64) -> TransferCommand<'static> {
    TransferCommand::CopyBufferToBuffer {
        source,
        source_offset: 0,
        destination,
        destination_offset: 0,
        size,
    }
}

fn transfer(commands: Vec<TransferCommand>) -> FrameOperation {
    FrameOperation::Transfer(TransferPacket {
        label: None,
        commands,
    })
}

fn packet(operations: Vec<FrameOperation>) -> CommandPacket {
    CommandPacket {
        label: None,
        operations,
    }
}

fn live_device() -> Option<VulkanDevice> {
    live_adapter().and_then(|live| live.open(GraphicsFeatures::empty()))
}

fn buffer(device: &VulkanDevice, memory: MemoryIntent, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("direct write target".into()),
            size: 256,
            usage,
            memory,
        })
        .unwrap()
}

fn target(device: &VulkanDevice) -> BufferHandle {
    buffer(
        device,
        MemoryIntent::CpuWriteOften,
        BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
    )
}

fn host_visible(device: &VulkanDevice, buffer: BufferHandle) -> bool {
    lock(&device.buffers)
        .get(buffer)
        .unwrap()
        .allocation
        .as_ref()
        .unwrap()
        .host_visible()
}

fn submit(device: &VulkanDevice, commands: Vec<TransferCommand>) -> acacia_rhi::SubmissionId {
    device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![packet(vec![transfer(commands)])],
        })
        .unwrap()
}

/// The transfers `device` counts while `work` runs.
fn counted(device: &VulkanDevice, work: impl FnOnce()) -> TransferStatistics {
    let before = device.transfer_statistics();
    work();
    device.transfer_statistics().since(before)
}

/// Copies the first `size` bytes of `source` out once every earlier submission has run.
fn read(device: &VulkanDevice, source: BufferHandle, size: u64) -> Vec<u8> {
    let readback = buffer(
        device,
        MemoryIntent::CpuReadback,
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let after = submit(device, vec![copy(source, readback, size)]);
    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..size,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(result) = future.as_mut().poll(&mut context) else {
        panic!("synchronous readback");
    };
    result.unwrap()
}

#[test]
fn live_idle_buffers_in_host_visible_memory_are_written_in_place() {
    let Some(device) = live_device() else {
        return;
    };
    for memory in [
        MemoryIntent::GpuOnly,
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
    ] {
        let written = buffer(
            &device,
            memory,
            BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        );
        let counted = counted(&device, || {
            submit(&device, vec![write(written, 8, vec![5; 32])]);
        });
        if host_visible(&device, written) {
            assert_eq!(
                (
                    counted.direct_buffer_writes,
                    counted.direct_buffer_bytes,
                    counted.staged_buffer_writes,
                    counted.staging_allocations
                ),
                (1, 32, 0, 0),
                "{memory:?}"
            );
            // A write the host applied leaves no GPU work behind it.
            assert!(device.buffer_idle(written).unwrap(), "{memory:?}");
        } else {
            assert_eq!(
                (counted.direct_buffer_writes, counted.staged_buffer_writes),
                (0, 1),
                "{memory:?}"
            );
        }
        assert_eq!(read(&device, written, 40)[8..], [5; 32], "{memory:?}");
    }
}

#[test]
fn live_a_write_behind_an_earlier_reader_of_its_range_is_staged() {
    let Some(device) = live_device() else {
        return;
    };
    let written = target(&device);
    let earlier = target(&device);
    let first = submit(&device, vec![write(written, 0, vec![1; 32])]);
    device.poll(PollMode::WaitFor(first)).unwrap();
    let counted = counted(&device, || {
        submit(
            &device,
            vec![
                copy(written, earlier, 16),
                write(written, 0, vec![2; 16]),
                write(written, 16, vec![3; 16]),
            ],
        );
    });
    if host_visible(&device, written) {
        // Only the write behind the copy waits for it; the bytes the copy does
        // not read are written in place.
        assert_eq!(
            (counted.staged_buffer_writes, counted.direct_buffer_writes),
            (1, 1)
        );
    } else {
        assert_eq!(
            (counted.staged_buffer_writes, counted.direct_buffer_writes),
            (2, 0)
        );
    }
    assert_eq!(read(&device, earlier, 16), [1; 16]);
    let mut expected = vec![2; 16];
    expected.extend([3; 16]);
    assert_eq!(read(&device, written, 32), expected);
}

#[test]
fn live_a_write_to_a_buffer_a_pending_submission_uses_is_staged() {
    let Some(device) = live_device() else {
        return;
    };
    let written = target(&device);
    device.hold_in_flight(written);
    assert!(!device.buffer_idle(written).unwrap());
    let mut id = None;
    let counted = counted(&device, || {
        id = Some(submit(&device, vec![write(written, 0, vec![4; 16])]));
    });
    assert_eq!(
        (counted.staged_buffer_writes, counted.direct_buffer_writes),
        (1, 0)
    );
    assert_eq!(
        lock(&device.buffers)
            .get(written)
            .unwrap()
            .last_submission
            .load(Ordering::Relaxed),
        id.unwrap().get()
    );
    assert_eq!(read(&device, written, 16), [4; 16]);
}

#[test]
fn live_a_later_write_never_changes_what_an_earlier_submission_reads() {
    let Some(device) = live_device() else {
        return;
    };
    let written = target(&device);
    let earlier = target(&device);
    let first = submit(&device, vec![write(written, 0, vec![1; 16])]);
    device.poll(PollMode::WaitFor(first)).unwrap();
    // Copies that keep the GPU busy, so the read below is likely still pending
    // when the next submission writes the same bytes.
    let ballast = |usage| {
        device
            .create_buffer(&BufferDescriptor {
                label: Some("ballast".into()),
                size: 8 << 20,
                usage,
                memory: MemoryIntent::GpuOnly,
            })
            .unwrap()
    };
    let (source, destination) = (
        ballast(BufferUsages::COPY_SRC),
        ballast(BufferUsages::COPY_DST),
    );
    let mut commands: Vec<_> = (0..32)
        .map(|_| copy(source, destination, 8 << 20))
        .collect();
    commands.push(copy(written, earlier, 16));
    submit(&device, commands);
    let counted = counted(&device, || {
        submit(&device, vec![write(written, 0, vec![2; 16])]);
    });
    assert_eq!(
        counted.staged_buffer_writes + counted.direct_buffer_writes,
        1
    );
    assert_eq!(read(&device, earlier, 16), [1; 16]);
    assert_eq!(read(&device, written, 16), [2; 16]);
}
