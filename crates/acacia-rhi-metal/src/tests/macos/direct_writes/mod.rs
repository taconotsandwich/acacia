use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    MemoryIntent, OrderedSubmission, PollMode, RhiDevice, SubmissionId, TransferCommand,
    TransferPacket, TransferStatistics,
};
use objc2_metal::{MTLCopyAllDevices, MTLDevice, MTLResource, MTLStorageMode};

use crate::macos::{capabilities::adapter_info, device::MetalDevice};

fn open_device() -> MetalDevice {
    let devices = MTLCopyAllDevices();
    let native = devices
        .iter()
        .next()
        .expect("this host exposes a Metal device");
    let info = adapter_info(0, &native);
    let queue = native
        .newCommandQueue()
        .expect("Metal allocated a command queue");
    MetalDevice::new(native, queue, info)
}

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

fn buffer(device: &MetalDevice, memory: MemoryIntent, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("direct write target".into()),
            size: 256,
            usage,
            memory,
        })
        .unwrap()
}

fn target(device: &MetalDevice) -> BufferHandle {
    buffer(
        device,
        MemoryIntent::CpuWriteOften,
        BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
    )
}

fn host_visible(device: &MetalDevice, buffer: BufferHandle) -> bool {
    matches!(
        device
            .buffers
            .lock()
            .get(buffer)
            .unwrap()
            .value
            .storageMode(),
        MTLStorageMode::Shared | MTLStorageMode::Managed
    )
}

fn submit(device: &MetalDevice, commands: Vec<TransferCommand>) -> SubmissionId {
    device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands,
                })],
            }],
        })
        .unwrap()
}

/// The transfers `device` counts while `work` runs.
fn counted(device: &MetalDevice, work: impl FnOnce()) -> TransferStatistics {
    let before = device.transfer_statistics();
    work();
    device.transfer_statistics().since(before)
}

/// Copies the first `size` bytes of `source` out on the GPU once every earlier submission has
/// run, so the bytes are the ones GPU commands see.
fn read(device: &MetalDevice, source: BufferHandle, size: u64) -> Vec<u8> {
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
    let Poll::Ready(result) = Future::poll(future.as_mut(), &mut context) else {
        panic!("synchronous readback");
    };
    result.unwrap()
}

#[test]
fn idle_buffers_in_shared_or_managed_storage_are_written_in_place() {
    let device = open_device();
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
fn a_write_behind_an_earlier_reader_of_its_range_is_staged() {
    let device = open_device();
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
fn a_write_to_a_buffer_a_pending_submission_uses_is_staged() {
    let device = open_device();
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
        device.buffers.lock().get(written).unwrap().last_submission,
        id
    );
    assert_eq!(read(&device, written, 16), [4; 16]);
}

#[test]
fn a_later_write_never_changes_what_an_earlier_submission_reads() {
    let device = open_device();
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
