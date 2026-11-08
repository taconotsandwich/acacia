use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::{Context, Poll, Waker},
    thread,
    time::Duration,
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    MemoryIntent, ObjectHandle, OrderedSubmission, PollMode, RhiDevice, RhiError, SubmissionId,
    TransferCommand, TransferPacket,
};
use objc2_metal::{MTLBuffer, MTLCopyAllDevices, MTLDevice, MTLStorageMode};

use super::submission_completed;
use crate::macos::{capabilities::adapter_info, device::MetalDevice, resources::MetalBuffer};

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
/// How long a map visit gives a write from another thread to land, were nothing holding it back.
const WRITER_GRACE: Duration = Duration::from_millis(100);
/// How long that writer waits for the visit to start before giving up.
const VISIT_START_TIMEOUT: Duration = Duration::from_secs(10);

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
            .storage_mode(),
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
                        data: vec![EARLIER_PATTERN; TARGET_SIZE as usize].into(),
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
    let mut commands = Vec::with_capacity(BALLAST_COPY_COUNT + 2);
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
    // The clear touches the written bytes first, so the write is staged and runs on the GPU
    // behind the ballast rather than being applied by the host at submit.
    commands.push(TransferCommand::ClearBuffer {
        buffer: target,
        offset: 0,
        size: None,
    });
    commands.push(TransferCommand::WriteBuffer {
        buffer: target,
        offset: 0,
        data: vec![LATEST_PATTERN; TARGET_SIZE as usize].into(),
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

fn tracked_buffer(device: &MetalDevice, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("tracked buffer".to_string()),
            size: 16,
            usage,
            memory: MemoryIntent::CpuWriteOften,
        })
        .expect("Metal allocated the tracked buffer")
}

fn last_submission(device: &MetalDevice, buffer: BufferHandle) -> Option<SubmissionId> {
    device
        .buffers
        .lock()
        .get(buffer)
        .expect("the tracked buffer remains registered")
        .last_submission
}

fn transfer(commands: Vec<TransferCommand>) -> OrderedSubmission {
    OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands,
            })],
        }],
    }
}

fn write(buffer: BufferHandle) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset: 0,
        data: vec![9; 16].into(),
    }
}

/// GPU work on `buffer`; a write to an idle buffer would be applied by the host instead.
fn clear(buffer: BufferHandle) -> TransferCommand<'static> {
    TransferCommand::ClearBuffer {
        buffer,
        offset: 0,
        size: None,
    }
}

#[test]
fn submissions_mark_every_buffer_they_use() {
    let device = open_device();
    let written = tracked_buffer(&device, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
    let copied = tracked_buffer(&device, BufferUsages::COPY_DST);
    let untouched = tracked_buffer(&device, BufferUsages::COPY_DST);
    let first = device
        .submit(transfer(vec![
            write(written),
            TransferCommand::CopyBufferToBuffer {
                source: written,
                source_offset: 0,
                destination: copied,
                destination_offset: 0,
                size: 16,
            },
        ]))
        .unwrap();
    assert_eq!(last_submission(&device, written), Some(first));
    assert_eq!(last_submission(&device, copied), Some(first));
    assert_eq!(last_submission(&device, untouched), None);

    let second = device.submit(transfer(vec![clear(written)])).unwrap();
    assert_eq!(last_submission(&device, written), Some(second));
    assert_eq!(last_submission(&device, copied), Some(first));

    device.poll(PollMode::WaitFor(second)).unwrap();
    for buffer in [written, copied, untouched] {
        assert!(device.buffer_idle(buffer).unwrap());
    }
    device.destroy(ObjectHandle::Buffer(written)).unwrap();
    assert!(device.buffer_idle(written).is_err());
}

#[test]
fn buffer_idle_retires_completed_submissions_without_a_poll() {
    let device = open_device();
    let buffer = tracked_buffer(&device, BufferUsages::COPY_DST);
    let id = device.submit(transfer(vec![clear(buffer)])).unwrap();
    let command_buffer = device
        .submissions
        .lock()
        .inflight
        .back()
        .expect("the clear is in flight")
        .command_buffer
        .clone();
    // Waiting on the command buffer itself completes the submission but leaves its
    // retirement to the device.
    command_buffer.wait_until_completed();
    assert_eq!(device.submissions.lock().latest_completed, None);
    assert!(device.buffer_idle(buffer).unwrap());
    assert_eq!(device.submissions.lock().latest_completed, Some(id));
}

/// The host reaches a buffer's bytes only inside the buffer, and only in storage it can map.
#[test]
fn buffer_bytes_stay_inside_a_buffer_the_host_can_reach() {
    let device = open_device();
    let reachable = device.native_buffer(MemoryIntent::CpuReadback);
    let length = reachable.argument().length();
    let whole = reachable
        .bytes(0..length)
        .expect("the whole buffer is reachable");
    assert_eq!(whole.len(), length);
    assert_eq!(
        reachable.bytes(length..length).map(|bytes| bytes.len()),
        Some(0)
    );
    assert!(reachable.bytes(length - 4..length + 1).is_none());
    assert!(reachable.bytes(length / 2..length / 4).is_none());
    let private = device.native_buffer(MemoryIntent::GpuOnly);
    assert_eq!(private.storage_mode(), MTLStorageMode::Private);
    assert!(private.bytes(0..1).is_none());
}

/// A readback that runs past the end of its buffer is refused rather than read.
#[test]
fn a_readback_past_the_end_of_its_buffer_is_refused() {
    let device = open_device();
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("short readback source".to_string()),
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("Metal allocated the readback source");
    let after = device.submit(transfer(vec![clear(buffer)])).unwrap();
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 8..17,
        after,
    });
    let Poll::Ready(refused) =
        Future::poll(future.as_mut(), &mut Context::from_waker(Waker::noop()))
    else {
        panic!("Metal answers a readback in its first poll");
    };
    assert!(matches!(refused, Err(RhiError::InvalidDescriptor { .. })));
}

/// A write submitted from another thread while a map visit runs waits for the visit to return,
/// rather than changing the bytes it reads.
#[test]
fn a_write_submitted_during_a_map_visit_waits_for_the_visit() {
    let device = open_device();
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("mapped while written".to_string()),
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("Metal allocated the mapped buffer");
    let cleared = device.submit(transfer(vec![clear(buffer)])).unwrap();
    let (visiting, visit_started) = mpsc::channel();
    let written = AtomicBool::new(false);
    let (device, written) = (&device, &written);
    let written_after = thread::scope(|scope| {
        let writer = scope.spawn(move || {
            visit_started.recv_timeout(VISIT_START_TIMEOUT).ok()?;
            // The buffer is idle, so the host would apply this write in place at submit.
            let id = device.submit(transfer(vec![write(buffer)])).unwrap();
            written.store(true, Ordering::SeqCst);
            Some(id)
        });
        let mut future = device.map_buffer(
            BufferReadback {
                buffer,
                range: 0..16,
                after: cleared,
            },
            Box::new(|bytes: &[u8]| {
                let seen = bytes.to_vec();
                visiting.send(()).unwrap();
                thread::sleep(WRITER_GRACE);
                assert!(
                    !written.load(Ordering::SeqCst),
                    "the write finished during the visit"
                );
                assert_eq!(bytes, seen, "the bytes changed during the visit");
            }),
        );
        let Poll::Ready(mapped) =
            Future::poll(future.as_mut(), &mut Context::from_waker(Waker::noop()))
        else {
            panic!("Metal maps a shared buffer in its first poll");
        };
        mapped.expect("the map visit ran");
        writer
            .join()
            .unwrap()
            .expect("the writer saw the visit start")
    });
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 0..16,
        after: written_after,
    });
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut Context::from_waker(Waker::noop()))
    else {
        panic!("Metal answers a readback in its first poll");
    };
    assert_eq!(
        bytes.unwrap(),
        vec![9; 16],
        "the write landed after the visit"
    );
}

impl MetalDevice {
    /// The native buffer of a new 64-byte buffer with `memory`.
    fn native_buffer(&self, memory: MemoryIntent) -> MetalBuffer {
        let handle = self
            .create_buffer(&BufferDescriptor {
                label: Some("bounds-checked buffer".to_string()),
                size: 64,
                usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                memory,
            })
            .expect("Metal allocated the buffer");
        self.buffers
            .lock()
            .get(handle)
            .expect("the buffer is registered")
            .value
            .clone()
    }
}
