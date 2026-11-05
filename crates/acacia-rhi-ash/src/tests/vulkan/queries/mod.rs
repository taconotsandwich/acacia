use std::{
    future::Future,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, QuerySetDescriptor,
    QuerySetHandle, QueryType, RhiDevice, TransferCommand, TransferPacket,
};
use ash::vk;

use super::{
    native_query_type, query_result_flags, read_completed_timestamps, written_query_slots,
};
use crate::vulkan::live_device::live_adapter;

#[test]
fn only_written_query_slots_are_reset_and_each_is_named_once() {
    let query_set = QuerySetHandle::PLACEHOLDER;
    let commands = vec![
        TransferCommand::WriteTimestamp {
            query_set,
            query_index: 0,
        },
        TransferCommand::WriteTimestamp {
            query_set,
            query_index: 0,
        },
        TransferCommand::WriteTimestamp {
            query_set,
            query_index: 3,
        },
        TransferCommand::ResolveQuerySet {
            query_set,
            first_query: 0,
            query_count: 4,
            destination: BufferHandle::PLACEHOLDER,
            destination_offset: 0,
        },
    ];

    assert_eq!(
        written_query_slots(&commands),
        vec![(query_set, 0), (query_set, 3)]
    );
}

#[test]
fn every_rhi_query_type_maps_to_its_vulkan_counterpart() {
    assert_eq!(
        native_query_type(QueryType::Occlusion),
        vk::QueryType::OCCLUSION
    );
    assert_eq!(
        native_query_type(QueryType::Timestamp),
        vk::QueryType::TIMESTAMP
    );
}

#[test]
fn resolved_results_wait_for_64_bit_values() {
    assert_eq!(
        query_result_flags(),
        vk::QueryResultFlags::WAIT | vk::QueryResultFlags::TYPE_64
    );
}

#[test]
fn live_timestamp_query_resolves_into_a_buffer() {
    let Some(live) = live_adapter() else {
        return;
    };
    let required =
        GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if !live.adapter.capabilities.features.contains(required) {
        return;
    }
    // Query set creation is validated against the selected features, so they must be selected.
    let Some(device) = live.open(required) else {
        return;
    };
    let query_set = device
        .create_query_set(&QuerySetDescriptor {
            label: Some("live timestamp query".to_string()),
            ty: QueryType::Timestamp,
            count: 1,
        })
        .expect("timestamp query creation succeeds");
    let resolved = device
        .create_buffer(&BufferDescriptor {
            label: Some("live timestamp resolve".to_string()),
            size: 256,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            memory: MemoryIntent::GpuOnly,
        })
        .expect("query resolve buffer creation succeeds");
    let readback = device
        .create_buffer(&BufferDescriptor {
            label: Some("live timestamp readback".to_string()),
            size: 8,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            memory: MemoryIntent::CpuReadback,
        })
        .expect("timestamp readback buffer creation succeeds");
    let submission = OrderedSubmission {
        label: Some("live timestamp resolve".to_string()),
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Transfer(TransferPacket {
                label: None,
                commands: vec![
                    TransferCommand::WriteTimestamp {
                        query_set,
                        query_index: 0,
                    },
                    TransferCommand::ResolveQuerySet {
                        query_set,
                        first_query: 0,
                        query_count: 1,
                        destination: resolved,
                        destination_offset: 0,
                    },
                    TransferCommand::CopyBufferToBuffer {
                        source: resolved,
                        source_offset: 0,
                        destination: readback,
                        destination_offset: 0,
                        size: 8,
                    },
                ],
            })],
        }],
    };
    let after = device
        .submit(submission)
        .expect("timestamp resolve submits");

    let request = acacia_rhi::TimestampReadback {
        query_set,
        range: 0..1,
        after,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let timestamps = loop {
        if let Some(results) = device.read_timestamps(&request).expect("poll timestamps") {
            break results;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timestamp readback timed out"
        );
        std::thread::yield_now();
    };
    assert_eq!(timestamps.values.len(), 1);
    assert_eq!(timestamps.valid_bits, Some(device.timestamp_valid_bits()));
    assert!(
        timestamps
            .valid_bits
            .is_some_and(|bits| (1..=64).contains(&bits))
    );

    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..8,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in its first poll");
    };
    assert_eq!(bytes.unwrap(), timestamps.values[0].to_ne_bytes());
    drop(future);
    device.destroy(ObjectHandle::QuerySet(query_set)).unwrap();
    device.destroy(ObjectHandle::Buffer(resolved)).unwrap();
    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
}

#[test]
fn timestamp_poll_does_not_read_queries_before_submission_completion() {
    let request = timestamp_request();
    for latest_completed in [None, acacia_rhi::SubmissionId::new(1)] {
        let progress = acacia_rhi::SubmissionProgress {
            latest_submitted: Some(request.after),
            latest_completed,
        };
        assert_eq!(
            read_completed_timestamps(&request, progress, 36, |_, _| {
                panic!("incomplete submission must not read possibly stale query results")
            })
            .unwrap(),
            None
        );
    }
}

#[test]
fn timestamp_poll_preserves_values_width_and_native_errors() {
    let request = timestamp_request();
    let progress = acacia_rhi::SubmissionProgress {
        latest_submitted: Some(request.after),
        latest_completed: Some(request.after),
    };
    let results = read_completed_timestamps(&request, progress, 36, |values, flags| {
        assert_eq!(flags, vk::QueryResultFlags::TYPE_64);
        values.copy_from_slice(&[0x0f_ffff_fffe, 2]);
        Ok(())
    })
    .unwrap()
    .unwrap();
    assert_eq!(results.values, [0x0f_ffff_fffe, 2]);
    assert_eq!(results.valid_bits, Some(36));
    assert_eq!(
        read_completed_timestamps(&request, progress, 36, |_, _| {
            Err(vk::Result::NOT_READY)
        })
        .unwrap(),
        None
    );
    assert!(matches!(
        read_completed_timestamps(&request, progress, 36, |_, _| {
            Err(vk::Result::ERROR_DEVICE_LOST)
        }),
        Err(acacia_rhi::RhiError::DeviceLost { .. })
    ));
    assert!(matches!(
        read_completed_timestamps(&request, progress, 36, |_, _| {
            Err(vk::Result::ERROR_UNKNOWN)
        }),
        Err(acacia_rhi::RhiError::Backend { .. })
    ));
}

fn timestamp_request() -> acacia_rhi::TimestampReadback {
    acacia_rhi::TimestampReadback {
        query_set: QuerySetHandle::PLACEHOLDER,
        range: 1..3,
        after: acacia_rhi::SubmissionId::new(2).unwrap(),
    }
}
