use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, RhiDevice, RhiError,
    SubmissionId, TransferCommand, TransferPacket,
};

use super::{readback_span, validate_submitted_after, ReadbackSpan};
use crate::vulkan::{device::VulkanDevice, instance::VulkanInstance};

#[test]
fn readback_ranges_preserve_the_requested_offset_and_length() {
    assert_eq!(
        readback_span(&(4..13), 16).unwrap(),
        ReadbackSpan {
            offset: 4,
            length: 9,
        }
    );
    assert!(readback_span(&(4..4), 16).is_err());
    assert!(readback_span(&(8..17), 16).is_err());
}

#[test]
fn a_readback_rejects_a_submission_that_was_never_submitted() {
    let after = SubmissionId::new(2).unwrap();
    let latest = SubmissionId::new(1);

    assert!(matches!(
        validate_submitted_after(after, latest),
        Err(RhiError::InvalidDescriptor {
            object: "buffer readback",
            ..
        })
    ));
}

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_written_buffer_reads_back_the_submitted_bytes() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    let device = VulkanDevice::new(
        Arc::clone(&instance),
        physical_device,
        adapter,
        GraphicsFeatures::empty(),
    )
    .expect("the Vulkan logical device is created");
    let buffer = device
        .create_buffer(&BufferDescriptor {
            label: Some("live readback buffer".to_string()),
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("readback buffer creation succeeds");
    let submission = OrderedSubmission {
        label: Some("live Vulkan readback write".to_string()),
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands: vec![TransferCommand::WriteBuffer {
                    buffer,
                    offset: 0,
                    data: vec![7; 16],
                }],
            })],
        }],
    };
    let after = device.submit(submission).expect("buffer write submits");

    let mut future = device.read_buffer(BufferReadback {
        buffer,
        range: 0..16,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in its first poll");
    };
    assert_eq!(bytes.unwrap(), vec![7; 16]);
    drop(future);
    device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
}
