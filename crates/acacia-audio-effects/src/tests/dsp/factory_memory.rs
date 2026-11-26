use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn processor_box_admission_precedes_construction_and_releases_on_factory_failure() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            build::<super::super::Gain>(&memory, || panic!("refused factory must not execute")),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    assert!(build::<super::super::Gain>(&memory, || Err(AudioError::CommandQueueFull)).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
