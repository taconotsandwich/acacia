use std::{
    sync::atomic::Ordering,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    AccessPlan, BufferAccess, BufferDescriptor, BufferHandle, BufferRange, BufferReadback,
    BufferUsages, BufferUse, CommandPacket, CommandPosition, CommandSite, ComputePassPacket,
    FrameOperation, GraphicsFeatures, MemoryIntent, OrderedSubmission, PollMode, RhiDevice,
    TransferCommand, TransferPacket, TransferStatistics,
};

use super::take_direct_writes;
use crate::vulkan::{
    device::{lock, VulkanDevice},
    live_device::live_adapter,
};

fn handle(index: u32) -> BufferHandle {
    BufferHandle::from_parts(index, 1).unwrap()
}

fn at(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn write(buffer: BufferHandle, offset: u64, data: Vec<u8>) -> TransferCommand {
    TransferCommand::WriteBuffer {
        buffer,
        offset,
        data,
    }
}

fn copy(source: BufferHandle, destination: BufferHandle, size: u64) -> TransferCommand {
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

fn access(
    position: CommandPosition,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position,
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

#[test]
fn writes_go_direct_unless_an_earlier_command_touches_their_range() {
    let [written, other, bound, scratch] = [1, 2, 3, 4].map(handle);
    let submission = OrderedSubmission {
        label: None,
        packets: vec![
            packet(vec![transfer(vec![
                write(written, 0, vec![1; 16]),
                copy(written, scratch, 16),
                write(written, 0, vec![2; 16]),
                write(written, 32, vec![3; 16]),
                write(written, 32, vec![4; 16]),
                write(other, 0, vec![5; 16]),
                write(written, 64, Vec::new()),
            ])]),
            packet(vec![
                FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: Vec::new(),
                }),
                transfer(vec![write(bound, 100, vec![6; 4])]),
            ]),
        ],
    };
    let destination = BufferUse::TransferDestination;
    let mut plan = AccessPlan {
        buffers: vec![
            access(at(0, 0), written, 0, Some(16), destination),
            access(at(0, 1), written, 0, Some(16), BufferUse::TransferSource),
            access(at(0, 1), scratch, 0, Some(16), destination),
            access(at(0, 2), written, 0, Some(16), destination),
            access(at(0, 3), written, 32, Some(16), destination),
            access(at(0, 4), written, 32, Some(16), destination),
            access(at(0, 5), other, 0, Some(16), destination),
            access(at(0, 6), written, 64, Some(0), destination),
            access(at(1, 2), bound, 0, None, BufferUse::StorageRead),
            access(at(2, 0), bound, 100, Some(4), destination),
        ],
        textures: Vec::new(),
    };
    let staged_plan: Vec<_> = plan
        .buffers
        .iter()
        .copied()
        .filter(|access| ![at(0, 0), at(0, 3), at(0, 4)].contains(&access.position))
        .collect();

    let direct = take_direct_writes(&submission, &mut plan, |buffer| buffer != other);

    // The first write has nothing before it, the second sits behind the copy
    // that reads its range, and the next two touch only bytes no GPU command
    // before them uses. An unwritable buffer, an empty write and a range a pass
    // binds whole all stay with the GPU.
    let chosen: Vec<_> = direct
        .iter()
        .map(|write| (write.position, write.buffer, write.offset, write.data))
        .collect();
    assert_eq!(
        chosen,
        [
            (at(0, 0), written, 0, &[1; 16][..]),
            (at(0, 3), written, 32, &[3; 16][..]),
            (at(0, 4), written, 32, &[4; 16][..]),
        ]
    );
    assert_eq!(plan.buffers, staged_plan);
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
