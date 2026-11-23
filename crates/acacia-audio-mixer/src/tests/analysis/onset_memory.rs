use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn onset_rejection_is_allocation_free_and_failed_preparation_releases_its_charge() {
    let options = OnsetOptions::default();
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), 0)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            OnsetAnalyzer::new(&options, 48_000, Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), u64::MAX)
        .unwrap();
    let analyzer = OnsetAnalyzer::new(&options, 48_000, Some(&memory)).unwrap();
    let required = memory.usage(None).reserved_bytes;
    drop(analyzer);
    memory.set_limit(None, required - 1).unwrap();
    assert!(matches!(
        OnsetAnalyzer::new(&options, 48_000, Some(&memory)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    assert!(matches!(
        OnsetAnalyzer::with_event_capacity(&options, 48_000, usize::MAX, Some(&memory)),
        Err(AudioError::InvalidParameter { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn retained_onset_events_remain_charged_after_the_detector_is_removed() {
    let memory = AudioMemory::default();
    let options = OnsetOptions {
        event_capacity: 1,
        ..Default::default()
    };
    let mut analyzer = OnsetAnalyzer::new(&options, 48_000, Some(&memory)).unwrap();
    let shared = analyzer.shared();
    let retained = memory.usage(None).reserved_bytes;
    let pcm = support::bursts(0.5);
    let operations = measure_memory_operations(|| analyzer.analyze(&pcm, 1, 48_000, 0));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let snapshot = shared.read().unwrap();
    assert_eq!((snapshot.onset_count, snapshot.dropped_events), (4, 3));
    drop(analyzer);
    let shared_bytes = memory.usage(None).reserved_bytes;
    assert!(shared_bytes > 0 && shared_bytes < retained);
    assert!(memory.set_limit(None, 0).is_err());
    let event = shared.poll().unwrap();
    assert!(event.strength > 0.0);
    assert_eq!(event.sample_rate, 48_000);
    assert!(shared.poll().is_none());
    assert_eq!(memory.usage(None).reserved_bytes, shared_bytes);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
