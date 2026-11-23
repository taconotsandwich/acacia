use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn format() -> AudioPcmFormat {
    AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    }
}

fn options() -> AudioPcmOptions {
    AudioPcmOptions {
        capacity_frames: 16,
    }
}

#[test]
fn pcm_budget_rejection_precedes_allocation() {
    for category in [None, Some(AudioMemoryCategory::Analysis)] {
        let memory = AudioMemory::default();
        memory.set_limit(category, 0).unwrap();
        let clock = Arc::new(DspClock::new(48_000));
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                subscribe(format(), clock.clone(), options(), Some(&memory)),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).rejected_allocations, 1);
    }
}

#[test]
fn pcm_ring_admission_failure_releases_the_prepared_tap_reservation() {
    let memory = AudioMemory::default();
    let clock = Arc::new(DspClock::new(48_000));
    let (tap, reader) = subscribe(format(), clock.clone(), options(), Some(&memory)).unwrap();
    let needed = memory.usage(None).reserved_bytes;
    drop(tap);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, needed - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            subscribe(format(), clock.clone(), options(), Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn pcm_storage_stays_charged_until_both_endpoints_release_it() {
    for reader_first in [false, true] {
        let memory = AudioMemory::default();
        let (mut tap, mut reader) = subscribe(
            format(),
            Arc::new(DspClock::new(48_000)),
            options(),
            Some(&memory),
        )
        .unwrap();
        let metadata = reader.reader.shared().clone();
        let live = memory.usage(None).reserved_bytes;
        assert!(live > 0);
        let operations = measure_memory_operations(|| tap.analyze(&[0.25; 8], 2, 48_000, 90));
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        if reader_first {
            drop(reader);
            assert_eq!(memory.usage(None).reserved_bytes, live);
            drop(tap);
        } else {
            drop(tap);
            let retained = memory.usage(None).reserved_bytes;
            assert!(retained > 0 && retained < live);
            let mut output = [0.0; 8];
            let operations = measure_memory_operations(|| {
                assert_eq!(reader.read(&mut output).unwrap().frames, 4);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(output, [0.25; 8]);
            drop(reader);
        }
        let metadata_only = memory.usage(None).reserved_bytes;
        assert!(metadata_only > 0 && metadata_only < live);
        assert_eq!(
            metadata_only,
            size_of::<crate::input::ring::CaptureShared>() as u64
        );
        drop(metadata);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}
