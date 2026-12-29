use super::*;
use std::hint::black_box;

#[test]
fn records_allocation_release_and_peak_live_bytes() {
    let operations = measure_memory_operations(|| {
        let first = black_box(Box::new(17_u32));
        let second = black_box(Box::new(29_u64));
        drop(first);
        drop(second);
    });
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 2,
            deallocations: 2,
            allocated_bytes: 12,
            deallocated_bytes: 12,
            peak_live_bytes: 12,
        }
    );
}

#[test]
fn existing_measurements_preserve_closure_results() {
    let (value, count) = allocations_during(|| black_box(Box::new(41_u32)));
    assert_eq!((*value, count), (41, 1));
    drop(value);
    let (value, bytes) = bytes_allocated_during(|| black_box(Box::new(43_u64)));
    assert_eq!((*value, bytes), (43, 8));
    drop(value);
    let (value, operations) = memory_operations_during(|| {
        let kept = black_box(Box::new(53_u64));
        drop(black_box(Box::new(59_u32)));
        kept
    });
    assert_eq!(*value, 53);
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 2,
            deallocations: 1,
            allocated_bytes: 12,
            deallocated_bytes: 4,
            peak_live_bytes: 12,
        }
    );
}

#[test]
fn panic_ends_measurement_on_the_thread() {
    let result = std::panic::catch_unwind(|| {
        measure_memory_operations(|| panic!("measurement interrupted"));
    });
    assert!(result.is_err());
    let operations = measure_memory_operations(|| drop(black_box(Box::new(47_u32))));
    assert_eq!((operations.allocations, operations.deallocations), (1, 1));
}

#[test]
fn refusal_fails_reservations_over_the_limit_only_while_it_runs() {
    let (over, under, grown) = refusing_allocations_over(64, || {
        let mut over = Vec::<u8>::new();
        let mut under = Vec::<u8>::new();
        let mut grown = black_box(vec![0_u8; 64]);
        (
            over.try_reserve_exact(65).is_err(),
            under.try_reserve_exact(64).is_ok(),
            grown.try_reserve_exact(1).is_err() && grown.len() == 64,
        )
    });
    assert!(over && under && grown);
    assert!(Vec::<u8>::new().try_reserve_exact(65).is_ok());
}

#[test]
fn refusal_ends_when_its_closure_panics() {
    let result = std::panic::catch_unwind(|| refusing_allocations_over(4096, || panic!("refusal interrupted")));
    assert!(result.is_err());
    assert!(Vec::<u8>::new().try_reserve_exact(4097).is_ok());
}
