use super::*;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn output_history_refuses_before_allocation_and_releases_with_its_owner() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let mut bytes = 0;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        match OutputCursor::new(12, &memory) {
            Err(AudioError::MemoryBudget {
                requested,
                available: 0,
                ..
            }) => bytes = requested,
            _ => panic!("output history must be admitted before allocation"),
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(bytes >= 12 * 192 * 4);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let cursor = OutputCursor::new(12, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert!(matches!(
        OutputCursor::new(1, &memory),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    drop(cursor);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn output_history_rejects_invalid_width_without_allocating() {
    let memory = AudioMemory::default();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for channels in [0, 65, u16::MAX] {
            assert!(matches!(
                OutputCursor::new(channels, &memory),
                Err(AudioError::InvalidParameter {
                    name: "output history",
                    ..
                })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn output_conversion_admits_all_storage_before_allocating_and_releases_with_adapter() {
    let layout = acacia_audio_core::SpeakerLayout::surround_7_1_4();
    let source = AudioPcmFormat {
        channels: 12,
        sample_rate: 48_000,
    };
    let destination = AudioPcmFormat {
        channels: 2,
        sample_rate: 44_100,
    };
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let mut bytes = 0;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        match FormatAdapter::new(source, destination, &layout, &memory) {
            Err(AudioError::MemoryBudget {
                requested,
                available: 0,
                ..
            }) => bytes = requested,
            _ => panic!("all conversion storage must be admitted before allocation"),
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(bytes > ResampleScratch::storage_bytes() as u64);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes - 1)
        .unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(
            matches!(FormatAdapter::new(source, destination, &layout, &memory),
            Err(AudioError::MemoryBudget { requested, .. }) if requested == bytes)
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let adapter = FormatAdapter::new(source, destination, &layout, &memory).unwrap();
    let owned_bytes = [
        adapter.source_pcm.capacity(),
        adapter.bank_pcm.capacity(),
        adapter.converted.capacity(),
        adapter.mixed.capacity(),
        adapter.mix_matrix.as_ref().unwrap().gains().len(),
    ]
    .into_iter()
    .sum::<usize>()
        * size_of::<f32>()
        + ResampleScratch::storage_bytes();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        owned_bytes as u64 + {
            let memory = acacia_audio_core::AudioMemory::default();
            let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
            memory.usage(None).reserved_bytes
        }
    );
    assert_eq!(
        bytes - owned_bytes as u64,
        2 * size_of::<acacia_audio_core::Speaker>() as u64
    );
    drop(adapter);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn identity_output_conversion_releases_preparation_only_storage() {
    let layout = acacia_audio_core::SpeakerLayout::stereo();
    let format = AudioPcmFormat {
        channels: 2,
        sample_rate: 48_000,
    };
    let memory = AudioMemory::default();
    let adapter = FormatAdapter::with_layout(format, format, &layout, &layout, &memory).unwrap();
    assert!(adapter.mix_matrix.is_none());
    let owned_bytes = [
        adapter.source_pcm.capacity(),
        adapter.bank_pcm.capacity(),
        adapter.converted.capacity(),
        adapter.mixed.capacity(),
    ]
    .into_iter()
    .sum::<usize>()
        * size_of::<f32>()
        + ResampleScratch::storage_bytes();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        owned_bytes as u64 + {
            let memory = acacia_audio_core::AudioMemory::default();
            let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
            memory.usage(None).reserved_bytes
        }
    );
    drop(adapter);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn invalid_output_conversion_refuses_without_allocating() {
    let layout = acacia_audio_core::SpeakerLayout::stereo();
    let format = AudioPcmFormat {
        channels: 2,
        sample_rate: 48_000,
    };
    let memory = AudioMemory::default();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for invalid in [
            AudioPcmFormat {
                channels: 0,
                ..format
            },
            AudioPcmFormat {
                channels: 65,
                ..format
            },
            AudioPcmFormat {
                sample_rate: 0,
                ..format
            },
            AudioPcmFormat {
                sample_rate: 1,
                ..format
            },
        ] {
            assert!(matches!(
                FormatAdapter::new(format, invalid, &layout, &memory),
                Err(AudioError::InvalidParameter {
                    name: "output conversion",
                    ..
                })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
