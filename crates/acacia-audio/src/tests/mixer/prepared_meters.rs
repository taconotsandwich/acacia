use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn meter_index_refusal_does_not_consume_its_source_and_clones_retain_one_charge() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let called = std::cell::Cell::new(false);
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(PreparedMeters::new(
            (0..2).map(|_| {
                called.set(true);
                Arc::new(BusMeter::default())
            }),
            &memory,
        ));
    });
    assert!(matches!(
        result.unwrap(),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(!called.get());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let a = Arc::new(BusMeter::default());
    let b = Arc::new(BusMeter::default());
    let meters = PreparedMeters::new([a.clone(), b.clone()].into_iter(), &memory).unwrap();
    assert!(Arc::ptr_eq(&meters[0], &a));
    assert!(Arc::ptr_eq(&meters[1], &b));
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0);
    let copy = meters.clone();
    drop(meters);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(copy);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    // The index never claims ownership of these independent shared meter allocations.
    assert_eq!(Arc::strong_count(&a), 1);
    assert_eq!(Arc::strong_count(&b), 1);
}

#[test]
fn meter_index_refuses_unrepresentable_capacity_before_visiting_source() {
    let memory = AudioMemory::default();
    let meter = Arc::new(BusMeter::default());
    let visits = std::cell::Cell::new(0usize);
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(PreparedMeters::new(
            (0..usize::MAX).map(|_| {
                visits.set(visits.get() + 1);
                meter.clone()
            }),
            &memory,
        ));
    });
    assert!(matches!(
        result.unwrap(),
        Err(AudioError::InvalidParameter { .. })
    ));
    assert_eq!(visits.get(), 0);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
