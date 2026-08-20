use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    GraphicsFeatures, MemoryIntent, ObjectHandle, OrderedSubmission, QuerySetDescriptor,
    QuerySetHandle, QueryType, RhiDevice, TransferCommand, TransferPacket,
};
use ash::vk;

use super::{native_query_type, query_result_flags, written_query_slots};
use crate::vulkan::{device::VulkanDevice, instance::VulkanInstance};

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

// The default suite runs on machines without a Vulkan loader or physical device.
#[test]
#[ignore]
fn live_timestamp_query_resolves_into_a_buffer() {
    let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
    let Some((physical_device, adapter)) = instance
        .advertised_adapter(0)
        .expect("the Vulkan adapter query succeeds")
    else {
        return;
    };
    let required =
        GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if !adapter.capabilities.features.contains(required) {
        return;
    }
    // Query set creation is validated against the selected features, so they must be selected.
    let device = VulkanDevice::new(Arc::clone(&instance), physical_device, adapter, required)
        .expect("the Vulkan logical device is created");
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

    let mut future = device.read_buffer(BufferReadback {
        buffer: readback,
        range: 0..8,
        after,
    });
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(bytes) = Future::poll(future.as_mut(), &mut context) else {
        panic!("Vulkan readback completes in its first poll");
    };
    assert_eq!(bytes.unwrap().len(), 8);
    drop(future);
    device.destroy(ObjectHandle::QuerySet(query_set)).unwrap();
    device.destroy(ObjectHandle::Buffer(resolved)).unwrap();
    device.destroy(ObjectHandle::Buffer(readback)).unwrap();
}
