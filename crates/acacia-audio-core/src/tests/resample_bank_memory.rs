use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn coefficient_table_refuses_before_allocating_even_when_another_owner_has_it_cached() {
    let first = AudioMemory::default();
    let _retained = first.resample_bank().unwrap();
    let memory = AudioMemory::default();
    let bytes = PreparedBank::storage_bytes();
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes - 1)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            Scratch::new(&memory),
            Err(AudioError::MemoryBudget { requested, .. }) if requested == bytes
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).rejected_allocations, 1);
}

#[test]
fn coefficient_residency_is_charged_once_per_owner_until_its_last_converter_releases_it() {
    let first = AudioMemory::default();
    let second = AudioMemory::default();
    let bytes = PreparedBank::storage_bytes();
    first.set_limit(None, bytes).unwrap();
    second.set_limit(None, bytes).unwrap();
    let a = first.resample_bank().unwrap();
    let retained = first.resample_bank().unwrap();
    let b = second.resample_bank().unwrap();
    assert!(Arc::ptr_eq(&a, &retained));
    assert!(!Arc::ptr_eq(&a, &b));
    assert!(Arc::ptr_eq(&a.bank, &b.bank));
    assert_eq!(first.usage(None).reserved_bytes, bytes);
    assert_eq!(second.usage(None).reserved_bytes, bytes);
    drop(a);
    assert_eq!(first.usage(None).reserved_bytes, bytes);
    drop(retained);
    assert_eq!(first.usage(None).reserved_bytes, 0);
    assert_eq!(second.usage(None).reserved_bytes, bytes);
    drop(b);
    assert_eq!(second.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_coefficient_lease_outlives_the_memory_owner_and_releases_its_reservation() {
    let budget = MemoryBudget::default();
    let mut cache = BankCache::default();
    let retained = cache.get(&budget).unwrap();
    let weak = Arc::downgrade(&retained);
    drop(cache);
    assert_eq!(
        budget.usage(None).reserved_bytes,
        PreparedBank::storage_bytes()
    );
    drop(retained);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
    assert!(weak.upgrade().is_none());
}

#[test]
fn prepared_resampling_reads_shared_coefficients_without_allocating_or_releasing_storage() {
    let memory = AudioMemory::default();
    let storage = memory
        .reserve(AudioMemoryCategory::Dsp, Scratch::storage_bytes() as u64)
        .unwrap();
    let mut scratch = Scratch::new(&memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    let operations = measure_memory_operations(|| {
        for ratio in [0.25, 1.0, 1.37, 4.5, 8.2, 15.9, 17.0, 2.0] {
            scratch.prepare_rate(ratio);
            for phase in 0..=PHASES {
                scratch.prepare_phase(phase);
            }
            assert!(scratch.kernels.iter().all(|value| value.is_finite()));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(scratch);
    drop(storage);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
