use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, FrameOperation, MemoryIntent,
    ObjectHandle, OrderedSubmission, PollMode, RhiDevice, TransferCommand, TransferPacket,
};
use objc2_metal::{MTLCopyAllDevices, MTLDevice, MTLResource, MTLStorageMode};

use crate::macos::{capabilities::adapter_info, device::MetalDevice};

/// Byte written by the submission named in the readback request.
const EARLIER_PATTERN: u8 = 0xAA;
/// Byte written by the latest submission the readback must observe.
const LATEST_PATTERN: u8 = 0xBB;
/// Size of the shared buffer covered by both writes and the readback.
const TARGET_SIZE: u64 = 256;
/// Size of each private scratch buffer used to delay the latest write.
const SCRATCH_SIZE: u64 = 8 * 1024 * 1024;
/// Number of full scratch-buffer copies queued ahead of the latest write.
const BALLAST_COPY_COUNT: usize = 64;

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

#[test]
fn a_shared_buffer_readback_observes_the_latest_submitted_write() {
    let device = open_device();
    let target = device
        .create_buffer(&BufferDescriptor {
            label: Some("shared readback target".to_string()),
            size: TARGET_SIZE,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("Metal allocated the shared readback target");
    assert_eq!(
        device
            .buffers
            .lock()
            .get(target)
            .expect("the target buffer remains registered")
            .value
            .storageMode(),
        MTLStorageMode::Shared,
        "the readback target uses shared storage"
    );
    let first_scratch = device
        .create_buffer(&BufferDescriptor {
            label: Some("readback ballast A".to_string()),
            size: SCRATCH_SIZE,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("Metal allocated the first ballast buffer");
    let second_scratch = device
        .create_buffer(&BufferDescriptor {
            label: Some("readback ballast B".to_string()),
            size: SCRATCH_SIZE,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("Metal allocated the second ballast buffer");

    let first = device
        .submit(OrderedSubmission {
            label: Some("shared readback earlier write".to_string()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![TransferCommand::WriteBuffer {
                        buffer: target,
                        offset: 0,
                        data: vec![EARLIER_PATTERN; TARGET_SIZE as usize],
                    }],
                })],
            }],
        })
        .expect("the earlier target write submitted");

    // This ballast is load-bearing. Without it, A and B are two 256-byte blits only
    // microseconds apart, so the broken readback often observes 0xBB by luck. Half a
    // gigabyte of blit traffic before B's write means that when A completes, B has
    // provably not written the target yet; the unfixed path reads 0xAA every time and
    // fails for the intended reason.
    let mut commands = Vec::with_capacity(BALLAST_COPY_COUNT + 1);
    for index in 0..BALLAST_COPY_COUNT {
        let (source, destination) = if index % 2 == 0 {
            (first_scratch, second_scratch)
        } else {
            (second_scratch, first_scratch)
        };
        commands.push(TransferCommand::CopyBufferToBuffer {
            source,
            source_offset: 0,
            destination,
            destination_offset: 0,
            size: SCRATCH_SIZE,
        });
    }
    commands.push(TransferCommand::WriteBuffer {
        buffer: target,
        offset: 0,
        data: vec![LATEST_PATTERN; TARGET_SIZE as usize],
    });
    let second = device
        .submit(OrderedSubmission {
            label: Some("shared readback latest write".to_string()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands,
                })],
            }],
        })
        .expect("the latest target write submitted");
    assert!(
        second > first,
        "the latest submission follows the submission named by the readback"
    );

    let mut future = device.read_buffer(BufferReadback {
        buffer: target,
        range: 0..TARGET_SIZE,
        after: first,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Metal shared-buffer readback completes in its first poll");
    };
    let bytes = bytes.expect("the shared-buffer readback succeeded");
    drop(future);

    assert_eq!(
        bytes.len(),
        TARGET_SIZE as usize,
        "the shared-buffer readback returned the requested byte count"
    );
    let earlier_pattern_count = bytes
        .iter()
        .filter(|&&byte| byte == EARLIER_PATTERN)
        .count();
    let latest_pattern_count = bytes.iter().filter(|&&byte| byte == LATEST_PATTERN).count();
    let first_mismatch = bytes
        .iter()
        .position(|&byte| byte != LATEST_PATTERN)
        .unwrap_or(bytes.len());
    assert_eq!(
        first_mismatch,
        bytes.len(),
        "shared-buffer readback first mismatched at index {first_mismatch}; \
         {earlier_pattern_count} bytes carry {EARLIER_PATTERN:#04X} and \
         {latest_pattern_count} bytes carry {LATEST_PATTERN:#04X}"
    );

    let progress = device
        .poll(PollMode::Poll)
        .expect("Metal reported submission progress after readback");
    assert!(
        progress
            .latest_completed
            .is_some_and(|completed| completed >= second),
        "shared-buffer readback completed through submission {}; latest completed was {:?}",
        second.get(),
        progress.latest_completed.map(|completed| completed.get())
    );

    device
        .destroy(ObjectHandle::Buffer(target))
        .expect("Metal destroyed the readback target");
    device
        .destroy(ObjectHandle::Buffer(first_scratch))
        .expect("Metal destroyed the first ballast buffer");
    device
        .destroy(ObjectHandle::Buffer(second_scratch))
        .expect("Metal destroyed the second ballast buffer");
}
