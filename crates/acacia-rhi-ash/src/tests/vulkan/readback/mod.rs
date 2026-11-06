use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, RhiDevice, RhiError,
    SubmissionId, TransferCommand, TransferPacket,
};

use super::{ReadbackSpan, readback_span, validate_submitted_after};
use crate::vulkan::live_device::live_adapter;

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

#[test]
fn live_written_buffer_reads_back_the_submitted_bytes() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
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
                    data: vec![7; 16].into(),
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
