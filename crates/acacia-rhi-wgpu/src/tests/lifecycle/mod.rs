use std::collections::HashSet;

use acacia_rhi::{ObjectKind, SubmissionId, table::Table};
use parking_lot::Mutex;

use crate::lifecycle::{remains_deferred, reserve_readback_handle};

#[test]
fn deferred_retirement_boundary_is_inclusive() {
    let id = SubmissionId::new(4).expect("nonzero");
    assert!(remains_deferred(Some(id), 3));
    assert!(!remains_deferred(Some(id), 4));
    assert!(!remains_deferred(None, 0));
}

#[test]
fn stale_handle_cannot_remove_a_new_generation() {
    let mut table = Table::new(ObjectKind::Sampler, 7);
    let first: acacia_rhi::SamplerHandle = table.insert(1u8);
    table.remove(first).expect("first generation is live");
    let second: acacia_rhi::SamplerHandle = table.insert(2u8);
    assert!(table.remove(first).is_err());
    assert_eq!(table.remove(second).expect("second is live"), 2);
}

#[test]
fn readback_reservation_rejects_a_second_map() {
    let active = Mutex::new(HashSet::new());
    assert!(reserve_readback_handle(&active, 7));
    assert!(!reserve_readback_handle(&active, 7));
    assert!(reserve_readback_handle(&active, 8));
}

#[test]
fn noop_map_buffer_and_wait_for_complete_and_retire_cleanly() {
    use acacia_rhi::{
        BufferDescriptor, BufferReadback, BufferUsages, CommandPacket, FrameOperation, MemoryIntent, ObjectHandle,
        OrderedSubmission, PollMode, RhiDevice, TransferCommand, TransferPacket,
    };

    let device = crate::headless_tests::noop_wgpu_device();
    let source = device
        .create_buffer(&BufferDescriptor {
            label: Some("noop src".into()),
            size: 16,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let staging = device
        .create_buffer(&BufferDescriptor {
            label: Some("noop staging".into()),
            size: 16,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();
    let submission = device
        .submit(OrderedSubmission {
            label: Some("noop readback".into()),
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![
                        TransferCommand::WriteBuffer {
                            buffer: source,
                            offset: 0,
                            data: vec![1u8; 16].into(),
                        },
                        TransferCommand::CopyBufferToBuffer {
                            source,
                            source_offset: 0,
                            destination: staging,
                            destination_offset: 0,
                            size: 16,
                        },
                    ],
                })],
            }],
        })
        .unwrap();
    device.destroy(ObjectHandle::Buffer(source)).unwrap();

    let mut observed_len = 0usize;
    crate::headless_tests::block_on(device.map_buffer(
        BufferReadback {
            buffer: staging,
            range: 0..16,
            after: submission,
        },
        Box::new(|mapped| {
            observed_len = mapped.len();
        }),
    ))
    .unwrap();
    assert_eq!(observed_len, 16);
    assert!(device.active_readbacks.lock().is_empty());
    assert_eq!(
        device.poll(PollMode::WaitFor(submission)).unwrap().latest_completed,
        Some(submission),
    );
    device.destroy(ObjectHandle::Buffer(staging)).unwrap();
}

#[test]
fn map_completion_waits_for_both_map_and_after_in_either_order_except_on_error() {
    use crate::lifecycle::MapCompletion;
    use acacia_rhi::RhiError;

    let mut map_first = MapCompletion {
        map_result: Some(Ok(())),
        #[cfg(not(target_arch = "wasm32"))]
        poll_error: None,
        after_complete: false,
        waker: None,
    };
    assert!(map_first.take_outcome(1, 2).is_none());
    assert!(matches!(map_first.take_outcome(2, 2), Some(Ok(()))));

    let mut after_first = MapCompletion {
        map_result: None,
        #[cfg(not(target_arch = "wasm32"))]
        poll_error: None,
        after_complete: false,
        waker: None,
    };
    assert!(after_first.take_outcome(2, 2).is_none());
    assert!(after_first.after_complete);
    after_first.map_result = Some(Ok(()));
    assert!(matches!(after_first.take_outcome(0, 2), Some(Ok(()))));

    let mut map_error = MapCompletion {
        map_result: Some(Err(RhiError::Backend {
            backend: acacia_rhi::BackendId::WGPU,
            code: "buffer_map".into(),
            message: "cancelled".into(),
        })),
        #[cfg(not(target_arch = "wasm32"))]
        poll_error: None,
        after_complete: false,
        waker: None,
    };
    assert!(matches!(map_error.take_outcome(0, 5), Some(Err(_))));
}
