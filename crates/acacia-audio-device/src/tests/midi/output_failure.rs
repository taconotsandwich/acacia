use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

#[test]
fn output_error_storage_preserves_utf8_and_refuses_without_allocating() {
    let memory = AudioMemory::default();
    let owner = memory.reserve(AudioMemoryCategory::Dsp, 0).unwrap();
    let error = AudioError::Device("故障".repeat(1024));
    let expected = error.to_string();
    memory.set_limit(None, expected.len() as u64).unwrap();
    let mut failure = None;
    let operations = measure_memory_operations(|| {
        failure = Some(Failure::new(&error, &owner));
    });
    let failure = failure.unwrap();
    assert_eq!(failure.as_str(), expected);
    assert_eq!(operations.allocated_bytes, expected.len() as u64);
    assert_eq!(memory.usage(None).reserved_bytes, expected.len() as u64);
    drop(failure);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, expected.len() as u64 - 1).unwrap();
    let operations = measure_memory_operations(|| {
        let refused = Failure::new(&error, &owner);
        assert!(refused.as_str().contains("memory budget"));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
