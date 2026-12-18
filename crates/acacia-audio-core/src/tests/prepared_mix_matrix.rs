use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn prepared_matrix_refuses_before_copying_and_shares_one_reservation_until_final_release() {
    let memory = AudioMemory::default();
    let matrix = AudioChannelMixMatrix::new(2, 2, vec![0.0, -0.5, 2.0, 0.0]).unwrap();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedMixMatrix::copy(&matrix, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedMixMatrix::copy(&matrix, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes,
        (crate::memory::arc_storage_bytes::<Shared>() + 4 * size_of::<f32>()) as u64
    );
    let mut retained = None;
    let operations = measure_memory_operations(|| retained = Some(prepared.clone()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    assert_eq!(retained.as_deref(), Some(&matrix));
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        PreparedMixMatrix::copy(&matrix, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    memory.set_limit(None, bytes).unwrap();
    let prepared = PreparedMixMatrix::copy(&matrix, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_default_matrix_admits_before_building_gains_and_transfers_retained_capacity() {
    let memory = AudioMemory::default();
    let layout = AudioSpeakerLayout::stereo();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedMixMatrix::for_layouts(&layout, &layout, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut gains = Vec::with_capacity(1024);
    gains.extend([1.0, 0.0, 0.0, 1.0]);
    let matrix = AudioChannelMixMatrix::new(2, 2, gains).unwrap();
    let prepared = PreparedMixMatrix::new(matrix, &memory).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        (crate::memory::arc_storage_bytes::<Shared>() + 1024 * size_of::<f32>()) as u64
    );
    assert_eq!(prepared.gains(), &[1.0, 0.0, 0.0, 1.0]);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
