use super::*;

fn prepare(memory: &AudioMemory) -> Result<RcBlock<dyn Fn(isize) -> isize>, AudioError> {
    block(memory, |reservation| {
        move |value: isize| {
            let _reservation = &reservation;
            value + 1
        }
    })
}

#[test]
fn framework_block_admission_precedes_allocation_and_follows_the_final_copy() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            prepare(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let block = prepare(&memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(bytes > std::mem::size_of::<MemoryReservation>() as u64);
    memory.set_limit(None, bytes).unwrap();
    let retained = block.clone();
    drop(block);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(retained.call((41,)), 42);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let retry = prepare(&memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(retry);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
