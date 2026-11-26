use super::*;
use crate::mixer::graph::meter::BusMeterInternal;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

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
                BusMeter::new(&memory)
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
    let meter_memory = AudioMemory::default();
    let a = BusMeter::new(&meter_memory).unwrap();
    let b = BusMeter::new(&meter_memory).unwrap();
    let meters = PreparedMeters::new([a.clone(), b.clone()].into_iter().map(Ok), &memory).unwrap();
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
    let meter = BusMeter::new(&AudioMemory::default()).unwrap();
    let visits = std::cell::Cell::new(0usize);
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(PreparedMeters::new(
            (0..usize::MAX).map(|_| {
                visits.set(visits.get() + 1);
                Ok(meter.clone())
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

#[test]
fn shared_bus_meter_admits_before_allocation_and_releases_after_last_observer() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            BusMeter::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<BusMeter>() as u64;
    memory.set_limit(None, bytes).unwrap();
    let meter = BusMeter::new(&memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let observer = Arc::clone(&meter);
    let operations = measure_memory_operations(|| {
        let temporary = Arc::clone(&observer);
        meter.update(&[0.25; 16], 2, 48_000);
        assert_eq!(temporary.read().rms_level(), 0.25);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(meter);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert_eq!(observer.read().peak_level(), 0.25);
    drop(observer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn failed_meter_factory_releases_the_index_and_previously_created_meters() {
    let memory = AudioMemory::default();
    let index = acacia_audio_core::memory::arc_storage_bytes::<PreparedMeters>()
        + 2 * size_of::<Arc<BusMeter>>();
    let meter = acacia_audio_core::memory::arc_storage_bytes::<BusMeter>();
    memory.set_limit(None, (index + meter) as u64).unwrap();
    let visits = std::cell::Cell::new(0);
    let result = PreparedMeters::new(
        (0..2).map(|_| {
            visits.set(visits.get() + 1);
            BusMeter::new(&memory)
        }),
        &memory,
    );
    assert!(matches!(
        result,
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert_eq!(visits.get(), 2);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).peak_bytes, (index + meter) as u64);
}
