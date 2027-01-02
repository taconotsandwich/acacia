use super::*;
use crate::AudioMemory;
use crate::engine::AudioClipInternal;
use crate::memory::AudioMemoryInternal;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn clip() -> AudioClip {
    AudioClip::buffered(vec![0.25; 16].into(), 48_000, 1, 16, 16.0 / 48_000.0)
}

#[test]
fn prepared_clip_owner_retains_its_charge_until_the_last_shared_handle_drops() {
    let memory = AudioMemory::default();
    let source = clip();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut prepared = None;
    let operations = measure_memory_operations(|| {
        prepared = Some(memory.allocate_clip_owner(|| Ok(source)).unwrap());
    });
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(retained, operations.allocated_bytes - operations.deallocated_bytes);
    assert_eq!(memory.samples().resident_bytes(), 0);
    let prepared = prepared.unwrap();
    let other = Arc::clone(&prepared);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(other);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn clip_owner_refusal_precedes_the_builder_and_builder_failure_releases_storage() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let mut invoked = false;
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.allocate_clip_owner(|| {
                invoked = true;
                Ok(clip())
            }),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert!(!invoked);
    assert_eq!(operations.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    assert!(
        memory
            .allocate_clip_owner(|| {
                assert!(memory.usage(None).reserved_bytes > 0);
                Err(super::super::invalid("failed clip construction"))
            })
            .is_err()
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
