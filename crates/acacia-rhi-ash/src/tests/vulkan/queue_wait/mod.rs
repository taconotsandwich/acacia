//! A thread that waits for an unfinished submission leaves the device to every other thread.

use std::{
    sync::{Arc, atomic::Ordering, mpsc},
    task::{Context, Poll, Waker},
    thread,
    time::{Duration, Instant},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation, GraphicsFeatures,
    MemoryIntent, ObjectHandle, OrderedSubmission, PollMode, RhiDevice, SubmissionId, TransferCommand, TransferPacket,
};
use ash::vk;

use super::InflightSubmission;
use crate::vulkan::{
    device::{VulkanDevice, lock},
    live_device::live_adapter,
    submission_lifetime::{OwnedCommandPool, OwnedFence, RecordedSubmission, RecordingResources},
};

/// How long work blocked behind a waiter is given before the test calls it blocked.
const PATIENCE: Duration = Duration::from_secs(5);

fn live_device() -> Option<VulkanDevice> {
    live_adapter().and_then(|live| live.open(GraphicsFeatures::empty()))
}

fn buffer(device: &VulkanDevice, memory: MemoryIntent, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("queue wait buffer".into()),
            size: 16,
            usage,
            memory,
        })
        .unwrap()
}

fn readback_buffer(device: &VulkanDevice) -> BufferHandle {
    buffer(
        device,
        MemoryIntent::CpuReadback,
        BufferUsages::MAP_READ | BufferUsages::COPY_DST,
    )
}

fn submit(device: &VulkanDevice, commands: Vec<TransferCommand>) -> SubmissionId {
    device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket { label: None, commands })],
            }],
        })
        .unwrap()
}

fn write(buffer: BufferHandle, data: Vec<u8>) -> TransferCommand<'static> {
    TransferCommand::WriteBuffer {
        buffer,
        offset: 0,
        data: data.into(),
    }
}

/// Submits a copy between two buffers of their own, work that always runs on the GPU.
fn submit_gpu_copy(device: &VulkanDevice) {
    let source = buffer(device, MemoryIntent::GpuOnly, BufferUsages::COPY_SRC);
    let destination = buffer(device, MemoryIntent::GpuOnly, BufferUsages::COPY_DST);
    submit(
        device,
        vec![TransferCommand::CopyBufferToBuffer {
            source,
            source_offset: 0,
            destination,
            destination_offset: 0,
            size: 16,
        }],
    );
    device.destroy(ObjectHandle::Buffer(source)).unwrap();
    device.destroy(ObjectHandle::Buffer(destination)).unwrap();
}

/// A readback buffer holding `bytes`, written by a submission that has completed.
fn written_readback(device: &VulkanDevice, bytes: [u8; 16]) -> (BufferHandle, SubmissionId) {
    let readback = readback_buffer(device);
    let written = submit(device, vec![write(readback, bytes.to_vec())]);
    device.poll(PollMode::WaitFor(written)).unwrap();
    (readback, written)
}

fn read(device: &VulkanDevice, buffer: BufferHandle, after: SubmissionId) -> Vec<u8> {
    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 0..16,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = future.as_mut().poll(&mut context) else {
        panic!("Vulkan readback completes in its first poll");
    };
    bytes.unwrap()
}

/// Registers a submission whose fence stays unsignaled until `signal`, as work the GPU has not
/// finished yet.
pub(in crate::vulkan) fn submit_unsignaled(device: &VulkanDevice) -> (SubmissionId, vk::Fence) {
    submit_unsignaled_with_resources(device, RecordingResources::default())
}

/// Registers an unsignaled submission that retains `group` until the fence is signaled and reaped.
#[cfg(debug_assertions)]
pub(in crate::vulkan) fn submit_unsignaled_with_bind_group(
    device: &VulkanDevice,
    group: acacia_rhi::BindGroupHandle,
) -> (SubmissionId, vk::Fence) {
    let mut resources = RecordingResources::default();
    resources.retain_bind_group(device, group).unwrap();
    submit_unsignaled_with_resources(device, resources)
}

fn submit_unsignaled_with_resources(device: &VulkanDevice, resources: RecordingResources) -> (SubmissionId, vk::Fence) {
    let owner = Arc::clone(&device.owner);
    let pool = OwnedCommandPool::new(Arc::clone(&owner), owner.queue_family_index()).unwrap();
    let fence = OwnedFence::new(owner).unwrap();
    let value = fence.value();
    let mut submissions = lock(&device.submissions);
    let id = submissions.ids.current().unwrap();
    submissions.ids.advance();
    submissions.latest_submitted = Some(id);
    submissions.inflight.push_back(InflightSubmission {
        id,
        fence: fence.into(),
        recording: RecordedSubmission::new(pool, resources),
        #[cfg(debug_assertions)]
        counts_for_transient_age: false,
        #[cfg(debug_assertions)]
        submitter: std::thread::current().id(),
    });
    (id, value)
}

/// Signals the fence of a submission `submit_unsignaled` registered.
pub(in crate::vulkan) fn signal(device: &VulkanDevice, fence: vk::Fence) {
    // SAFETY: the fence is live, unsignaled and has no pending signal. Every other thread of
    // the test has finished, is waiting for this fence, or is blocked behind that waiter, so
    // none uses the queue, which an empty submission needs externally synchronized.
    unsafe { device.owner.raw().queue_submit(device.owner.queue(), &[], fence) }.unwrap();
}

/// Runs `wait` on one thread until it waits for the submission behind `fence`, then `work` on
/// another. Signals the fence once `work` finishes or `PATIENCE` runs out, and returns whether
/// `work` finished while `wait` was still waiting, with what `wait` returned.
pub(in crate::vulkan) fn finishes_during_wait<T: Send>(
    device: &VulkanDevice,
    fence: vk::Fence,
    wait: impl FnOnce() -> T + Send,
    work: impl FnOnce() + Send,
) -> (bool, T) {
    let earlier_waits = device.fence_waits.load(Ordering::SeqCst);
    thread::scope(|scope| {
        let waiter = scope.spawn(wait);
        let deadline = Instant::now() + PATIENCE;
        while device.fence_waits.load(Ordering::SeqCst) == earlier_waits {
            if Instant::now() > deadline {
                signal(device, fence);
                panic!("the waiter never began waiting");
            }
            thread::sleep(Duration::from_millis(1));
        }
        let (finished, receiver) = mpsc::channel();
        let worker = scope.spawn(move || {
            work();
            let _ = finished.send(());
        });
        let finished = receiver.recv_timeout(PATIENCE).is_ok();
        let waiting = !waiter.is_finished();
        signal(device, fence);
        worker.join().unwrap();
        (finished && waiting, waiter.join().unwrap())
    })
}

#[test]
fn live_a_submit_completes_while_another_thread_polls_for_an_unfinished_submission() {
    let Some(device) = live_device() else {
        return;
    };
    let (held, fence) = submit_unsignaled(&device);

    let (finished, progress) = finishes_during_wait(
        &device,
        fence,
        || device.poll(PollMode::WaitFor(held)).unwrap(),
        || submit_gpu_copy(&device),
    );

    assert!(finished, "a submit waited for another thread's poll");
    assert!(progress.latest_completed >= Some(held));
}

#[test]
fn live_a_submit_completes_while_another_thread_reads_back_behind_an_unfinished_submission() {
    let Some(device) = live_device() else {
        return;
    };
    let (readback, _) = written_readback(&device, [7; 16]);
    let (held, fence) = submit_unsignaled(&device);

    let (finished, bytes) = finishes_during_wait(
        &device,
        fence,
        || read(&device, readback, held),
        || submit_gpu_copy(&device),
    );

    assert!(finished, "a submit waited for another thread's readback");
    assert_eq!(bytes, [7; 16]);
}

#[test]
fn live_resources_come_and_go_while_another_thread_reads_back_behind_an_unfinished_submission() {
    let Some(device) = live_device() else {
        return;
    };
    let (readback, _) = written_readback(&device, [7; 16]);
    let (held, fence) = submit_unsignaled(&device);

    let (finished, bytes) = finishes_during_wait(
        &device,
        fence,
        || read(&device, readback, held),
        || {
            let created = readback_buffer(&device);
            device.destroy(ObjectHandle::Buffer(created)).unwrap();
        },
    );

    assert!(finished, "a resource waited for another thread's readback");
    assert_eq!(bytes, [7; 16]);
}

#[test]
fn live_a_readback_leaves_later_work_on_other_buffers_unwaited() {
    let Some(device) = live_device() else {
        return;
    };
    let (readback, written) = written_readback(&device, [7; 16]);
    let (_, fence) = submit_unsignaled(&device);

    let (sender, receiver) = mpsc::channel();
    let bytes = thread::scope(|scope| {
        scope.spawn(|| sender.send(read(&device, readback, written)).unwrap());
        let bytes = receiver.recv_timeout(PATIENCE);
        signal(&device, fence);
        bytes
    });

    assert_eq!(
        bytes.expect("a readback waited for later work that leaves its buffer alone"),
        [7; 16]
    );
}

#[test]
fn live_a_readback_waits_for_later_work_on_its_buffer() {
    let Some(device) = live_device() else {
        return;
    };
    let (readback, written) = written_readback(&device, [7; 16]);
    let (held, fence) = submit_unsignaled(&device);
    // As if the held submission used the buffer, so its work may still be writing it.
    lock(&device.buffers)
        .get(readback)
        .unwrap()
        .last_submission
        .store(held.value(), Ordering::Relaxed);

    let (waited, bytes) = finishes_during_wait(&device, fence, || read(&device, readback, written), || {});

    assert!(waited, "a readback copied before its submission fence was signaled");
    assert_eq!(bytes, [7; 16]);
}

#[test]
fn live_a_direct_write_during_a_readback_wait_lands_before_the_copy() {
    let Some(device) = live_device() else {
        return;
    };
    let (readback, _) = written_readback(&device, [7; 16]);
    let (held, fence) = submit_unsignaled(&device);
    let before = device.transfer_statistics();

    let (finished, bytes) = finishes_during_wait(
        &device,
        fence,
        || read(&device, readback, held),
        || {
            submit(&device, vec![write(readback, vec![9; 16])]);
        },
    );

    assert!(finished, "a direct write waited for another thread's readback");
    // The write was applied by the host, under the gate that also covers the copy.
    assert_eq!(device.transfer_statistics().since(before).direct_buffer_writes, 1);
    assert_eq!(bytes, [9; 16]);
}
