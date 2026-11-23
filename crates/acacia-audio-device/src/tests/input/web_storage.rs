use super::*;

#[test]
fn web_transfer_admission_and_pending_owners_share_one_charge() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let mut bytes = 0;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        match reserve(&memory, 512, 2, 47) {
            Err(AudioError::MemoryBudget {
                requested,
                available: 0,
                ..
            }) => bytes = requested,
            _ => panic!("transfer storage must be admitted before allocation"),
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(bytes >= 196_608);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let owner = reserve(&memory, 512, 2, 47).unwrap();
    let pending_connect = owner.clone();
    let pending_close = owner.clone();
    drop(owner);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(pending_close);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(pending_connect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn web_transfer_capacities_cannot_wrap_before_admission() {
    let memory = AudioMemory::default();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for (frames, channels, buffers) in [
            (u32::MAX, 64, u32::MAX),
            (0, 2, 2),
            (512, 65, 2),
            (512, 2, 1),
        ] {
            assert!(matches!(
                reserve(&memory, frames, channels, buffers),
                Err(AudioError::InvalidParameter {
                    name: "capture transfer buffers",
                    ..
                })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).rejected_allocations, 0);
}
