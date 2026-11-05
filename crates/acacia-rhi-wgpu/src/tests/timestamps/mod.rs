use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use acacia_rhi::{
    AdapterRequest, CommandPacket, DeviceClass, DeviceDescriptor, FrameOperation, GraphicsFeatures,
    GraphicsRequirements, ObjectHandle, OrderedSubmission, QuerySetDescriptor, QueryType,
    RhiBackendFactory, RhiDevice, RhiError, SubmissionId, TimestampReadback, TransferCommand,
    TransferPacket,
};

use crate::{
    WgpuBackendFactory,
    device::WgpuDevice,
    headless_tests::{block_on, gpu_is_required, required_software_adapter, reserve_native_device},
};

#[test]
fn timestamps_schedule_once_then_poll_to_ready_and_release_resources() {
    let _device_reservation = reserve_native_device();
    let Some(device) = timestamp_device() else {
        return;
    };
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let request = write_timestamps(device.as_ref());
    assert_eq!(device.read_timestamps(&request).unwrap(), None);
    let staging = native.timestamp_readbacks.lock()[&request.query_set.to_bits()]
        .staging
        .clone();
    let conflict = TimestampReadback {
        range: 0..1,
        ..request.clone()
    };
    assert!(matches!(
        device.read_timestamps(&conflict),
        Err(RhiError::InvalidDescriptor { .. })
    ));
    assert_eq!(native.timestamp_readbacks.lock().len(), 1);
    assert_eq!(
        native.timestamp_readbacks.lock()[&request.query_set.to_bits()].staging,
        staging
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    let results = loop {
        if let Some(results) = device.read_timestamps(&request).unwrap() {
            break results;
        }
        assert_eq!(
            native.timestamp_readbacks.lock()[&request.query_set.to_bits()].staging,
            staging
        );
        assert!(
            Instant::now() < deadline,
            "timestamp map did not complete through polling"
        );
        std::thread::yield_now();
    };
    assert_eq!(results.values.len(), 2);
    let reference = resolve_reference(device.as_ref(), &request);
    assert_eq!(results.values, reference);
    assert_eq!(results.valid_bits, None);
    assert!(native.timestamp_readbacks.lock().is_empty());
    device
        .destroy(ObjectHandle::QuerySet(request.query_set))
        .unwrap();
    assert!(matches!(
        device.read_timestamps(&request),
        Err(RhiError::InvalidHandle { .. })
    ));
}

fn resolve_reference(device: &dyn RhiDevice, request: &TimestampReadback) -> Vec<u64> {
    use acacia_rhi::{BufferDescriptor, BufferReadback, BufferUsages, MemoryIntent};
    let resolved = device
        .create_buffer(&BufferDescriptor {
            label: None,
            size: 256,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let staging = device
        .create_buffer(&BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            memory: MemoryIntent::CpuReadback,
        })
        .unwrap();
    let after = device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![
                        TransferCommand::ResolveQuerySet {
                            query_set: request.query_set,
                            first_query: 0,
                            query_count: 2,
                            destination: resolved,
                            destination_offset: 0,
                        },
                        TransferCommand::CopyBufferToBuffer {
                            source: resolved,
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
    let bytes = block_on(device.read_buffer(BufferReadback {
        buffer: staging,
        range: 0..16,
        after,
    }))
    .unwrap();
    device.destroy(ObjectHandle::Buffer(resolved)).unwrap();
    device.destroy(ObjectHandle::Buffer(staging)).unwrap();
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&word| u64::from_ne_bytes(word))
        .collect()
}

#[test]
fn timestamp_validation_does_not_schedule_invalid_requests() {
    let _device_reservation = reserve_native_device();
    let Some(device) = timestamp_device() else {
        return;
    };
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let request = write_timestamps(device.as_ref());
    for (start, end) in [(0, 0), (2, 1), (0, 3)] {
        let invalid = TimestampReadback {
            range: start..end,
            ..request.clone()
        };
        assert!(matches!(
            device.read_timestamps(&invalid),
            Err(RhiError::InvalidDescriptor { .. })
        ));
    }
    let unsubmitted = TimestampReadback {
        after: SubmissionId::new(request.after.get() + 1).unwrap(),
        ..request.clone()
    };
    assert!(matches!(
        device.read_timestamps(&unsubmitted),
        Err(RhiError::InvalidDescriptor { .. })
    ));
    let occlusion = device
        .create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Occlusion,
            count: 2,
        })
        .unwrap();
    assert!(matches!(
        device.read_timestamps(&TimestampReadback {
            query_set: occlusion,
            ..request.clone()
        }),
        Err(RhiError::InvalidDescriptor { .. })
    ));
    assert!(native.timestamp_readbacks.lock().is_empty());
    device.destroy(ObjectHandle::QuerySet(occlusion)).unwrap();
    device
        .destroy(ObjectHandle::QuerySet(request.query_set))
        .unwrap();
}

#[test]
fn timestamp_mapping_errors_and_query_destruction_clean_pending_requests() {
    let _device_reservation = reserve_native_device();
    let Some(device) = timestamp_device() else {
        return;
    };
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let request = write_timestamps(device.as_ref());
    assert_eq!(device.read_timestamps(&request).unwrap(), None);
    // Cancelling the real map before its callback is delivered exercises the backend error path.
    native.timestamp_readbacks.lock()[&request.query_set.to_bits()]
        .staging
        .unmap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match device.read_timestamps(&request) {
            Err(RhiError::Backend { code, .. }) => {
                assert_eq!(code, "timestamp_map");
                break;
            }
            Ok(None) => {
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            result => panic!("expected a cancelled map error, got {result:?}"),
        }
    }
    assert!(native.timestamp_readbacks.lock().is_empty());
    assert_eq!(device.read_timestamps(&request).unwrap(), None);
    let completion =
        Arc::clone(&native.timestamp_readbacks.lock()[&request.query_set.to_bits()].completion);
    device
        .destroy(ObjectHandle::QuerySet(request.query_set))
        .unwrap();
    assert!(native.timestamp_readbacks.lock().is_empty());
    assert!(completion.lock().as_ref().is_some_and(Result::is_err));
}

#[test]
fn dropping_device_cancels_pending_timestamp_mapping() {
    let _device_reservation = reserve_native_device();
    let Some(device) = timestamp_device() else {
        return;
    };
    let request = write_timestamps(device.as_ref());
    assert_eq!(device.read_timestamps(&request).unwrap(), None);
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let completion =
        Arc::clone(&native.timestamp_readbacks.lock()[&request.query_set.to_bits()].completion);
    drop(device);
    assert!(completion.lock().as_ref().is_some_and(Result::is_err));
}

#[test]
fn timestamp_device_loss_is_reported_and_releases_pending_resources() {
    let _device_reservation = reserve_native_device();
    let Some(device) = timestamp_device() else {
        return;
    };
    let request = write_timestamps(device.as_ref());
    assert_eq!(device.read_timestamps(&request).unwrap(), None);
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    *native.lost.lock() = Some("test device loss notification".into());
    assert!(matches!(
        device.read_timestamps(&request),
        Err(RhiError::DeviceLost { .. })
    ));
    assert!(native.timestamp_readbacks.lock().is_empty());
}

fn write_timestamps(device: &dyn RhiDevice) -> TimestampReadback {
    let scratch = device
        .create_buffer(&acacia_rhi::BufferDescriptor {
            label: Some("timestamp test workload".into()),
            size: 4096,
            usage: acacia_rhi::BufferUsages::COPY_DST,
            memory: acacia_rhi::MemoryIntent::GpuOnly,
        })
        .unwrap();
    let query_set = device
        .create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Timestamp,
            count: 2,
        })
        .unwrap();
    let after = device
        .submit(OrderedSubmission {
            label: None,
            packets: vec![CommandPacket {
                label: None,
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: vec![
                        TransferCommand::WriteTimestamp {
                            query_set,
                            query_index: 0,
                        },
                        TransferCommand::ClearBuffer {
                            buffer: scratch,
                            offset: 0,
                            size: Some(4096),
                        },
                        TransferCommand::WriteTimestamp {
                            query_set,
                            query_index: 1,
                        },
                        TransferCommand::ClearBuffer {
                            buffer: scratch,
                            offset: 0,
                            size: Some(4096),
                        },
                    ],
                })],
            }],
        })
        .unwrap();
    device.destroy(ObjectHandle::Buffer(scratch)).unwrap();
    TimestampReadback {
        query_set,
        range: 0..2,
        after,
    }
}

fn timestamp_device() -> Option<Arc<dyn RhiDevice>> {
    let factory = WgpuBackendFactory::new();
    let require_software = required_software_adapter();
    let required =
        GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    let adapters = block_on(factory.enumerate_adapters(None)).expect("enumerate adapters");
    let Some(index) = adapters.iter().position(|adapter| {
        (adapter.device_class == DeviceClass::Software) == require_software
            && adapter.capabilities.features.contains(required)
    }) else {
        let expected = if require_software {
            "software"
        } else {
            "hardware"
        };
        assert!(!gpu_is_required(), "{expected} timestamp adapter required");
        eprintln!("skip: no {expected} adapter with encoder timestamp support");
        return None;
    };
    Some(
        block_on(factory.open_device(AdapterRequest {
            adapter_index: index.try_into().unwrap(),
            compatible_surface: None,
            device: DeviceDescriptor {
                label: Some("nonblocking timestamp test".into()),
                requirements: GraphicsRequirements {
                    features: required,
                    ..GraphicsRequirements::default()
                },
                optional_features: GraphicsFeatures::empty(),
            },
        }))
        .expect("open timestamp adapter")
        .device,
    )
}
