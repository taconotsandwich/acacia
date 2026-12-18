use crate::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_core::{AudioError, AudioMemory};

use crate::voice::time_stretch::PreparedTimeStretch;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn time_stretch_preparation_admits_mapping_and_releases_partial_preparation() {
    let memory = AudioMemory::default();
    let options = crate::voice::time_stretch::AudioTimeStretchOptions::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedTimeStretch::new(options, 2, 48_000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedTimeStretch::new(options, 2, 48_000, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(bytes > size_of::<PreparedTimeStretch>() as u64);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        PreparedTimeStretch::new(options, 2, 48_000, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let prepared = PreparedTimeStretch::new(options, 2, 48_000, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
