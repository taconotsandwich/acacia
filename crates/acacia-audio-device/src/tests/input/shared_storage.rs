use super::*;
use crate::input::AudioTimestampSource;

const FORMAT: AudioPcmFormat = AudioPcmFormat {
    channels: 2,
    sample_rate: 48_000,
};

#[test]
fn shared_unit_selects_each_capture_before_channel_conversion() {
    let memory = AudioMemory::default();
    let callback = callback();
    let destinations = [Some(0), Some(1), None].map(|source_channel| Destination {
        format: AudioPcmFormat {
            channels: 1,
            ..FORMAT
        },
        source_channel,
        callback: &callback,
        memory: &memory,
    });
    let mut buffers = CaptureBuffers::new(512, FORMAT, destinations.into_iter(), 0).unwrap();
    let mut observed = [0.0; 3];
    for (index, sink) in buffers.sinks.iter_mut().enumerate() {
        sink.adapter.push(
            &[0.5, -0.5].repeat(128),
            CaptureTimestamp {
                host_time_nanos: 1_000_000_000,
                callback_delay_nanos: 0,
                source: AudioTimestampSource::Host,
            },
            |block, _| observed[index] = block[0],
        );
    }
    assert_eq!(observed, [0.5, -0.5, 0.0]);
    drop(buffers);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert!(
        CaptureBuffers::new(
            512,
            FORMAT,
            [Destination {
                format: AudioPcmFormat {
                    channels: 1,
                    ..FORMAT
                },
                source_channel: Some(2),
                callback: &callback,
                memory: &memory,
            }]
            .into_iter(),
            0
        )
        .is_err()
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

fn callback() -> Input {
    Arc::new(Mutex::new(Box::new(|_, _| {})))
}

#[test]
fn shared_capture_admits_storage_before_allocating_and_releases_on_drop() {
    let memory = AudioMemory::default();
    let callback = callback();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let mut bytes = 0;
    let operations =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            match CaptureBuffers::new(
                4096,
                FORMAT,
                [Destination {
                    source_channel: None,
                    format: FORMAT,
                    callback: &callback,
                    memory: &memory,
                }]
                .into_iter(),
                size_of::<CaptureBuffers>(),
            ) {
                Err(AudioError::MemoryBudget {
                    requested,
                    available: 0,
                    ..
                }) => bytes = requested,
                _ => panic!("shared storage must be admitted before allocation"),
            }
        });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(bytes >= 4096 * 2 * 4 + size_of::<Sink>() as u64);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let buffers = CaptureBuffers::new(
        4096,
        FORMAT,
        [Destination {
            source_channel: None,
            format: FORMAT,
            callback: &callback,
            memory: &memory,
        }]
        .into_iter(),
        size_of::<CaptureBuffers>(),
    )
    .unwrap();
    assert_eq!(buffers.samples.len(), 8192);
    assert_eq!(buffers.sinks.len(), 1);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(buffers);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn shared_capture_rolls_back_when_another_input_cannot_afford_conversion() {
    let first = AudioMemory::default();
    let second = AudioMemory::default();
    let callback = callback();
    let different = AudioPcmFormat {
        channels: 1,
        sample_rate: 44_100,
    };
    second
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let destinations = || {
        [
            Destination {
                source_channel: None,
                format: FORMAT,
                callback: &callback,
                memory: &first,
            },
            Destination {
                source_channel: None,
                format: different,
                callback: &callback,
                memory: &second,
            },
        ]
        .into_iter()
    };
    assert!(matches!(
        CaptureBuffers::new(512, FORMAT, destinations(), size_of::<CaptureBuffers>()),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert_eq!(first.usage(None).reserved_bytes, 0);
    assert_eq!(second.usage(None).reserved_bytes, 0);
    assert_eq!(Arc::strong_count(&callback), 1);
    second
        .set_limit(Some(AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    let buffers =
        CaptureBuffers::new(512, FORMAT, destinations(), size_of::<CaptureBuffers>()).unwrap();
    assert!(first.usage(None).reserved_bytes > 4096);
    assert!(second.usage(None).reserved_bytes > 198_144);
    assert_eq!(Arc::strong_count(&callback), 3);
    drop(buffers);
    assert_eq!(first.usage(None).reserved_bytes, 0);
    assert_eq!(second.usage(None).reserved_bytes, 0);
    assert_eq!(Arc::strong_count(&callback), 1);
}

#[test]
fn shared_capture_dispatches_without_allocating_and_changes_owner_on_rebuild() {
    let first = AudioMemory::default();
    let second = AudioMemory::default();
    let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = frames.clone();
    let callback: Input = Arc::new(Mutex::new(Box::new(move |samples, _| {
        observed.fetch_add(samples.len() / 2, std::sync::atomic::Ordering::Relaxed);
    })));
    let prepare = |memory| {
        CaptureBuffers::new(
            512,
            FORMAT,
            [Destination {
                source_channel: None,
                format: FORMAT,
                callback: &callback,
                memory,
            }]
            .into_iter(),
            size_of::<CaptureBuffers>(),
        )
        .unwrap()
    };
    let mut buffers = prepare(&first);
    buffers.samples.fill(0.25);
    let timestamp = CaptureTimestamp {
        host_time_nanos: 1_000_000,
        callback_delay_nanos: 0,
        source: AudioTimestampSource::Host,
    };
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for sink in &mut buffers.sinks {
            let mut callback = sink.callback.try_lock().unwrap();
            sink.adapter
                .push(&buffers.samples, timestamp, |samples, time| {
                    callback(samples, time)
                });
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(frames.load(std::sync::atomic::Ordering::Relaxed), 512);
    let bytes = first.usage(None).reserved_bytes;
    drop(buffers);
    let replacement = prepare(&second);
    assert_eq!(first.usage(None).reserved_bytes, 0);
    assert_eq!(second.usage(None).reserved_bytes, bytes);
    drop(replacement);
    assert_eq!(second.usage(None).reserved_bytes, 0);
}
