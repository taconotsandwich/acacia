use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn restart_signal_admission_precedes_allocation_and_follows_every_owner() {
    let memory = acacia_audio_core::AudioMemory::default();
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<RestartSignal>() as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            RestartSignal::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let mut signal = None;
    let operations = measure_memory_operations(|| {
        signal = Some(RestartSignal::new(&memory).unwrap());
    });
    assert_eq!(operations.allocated_bytes, bytes);
    let signal = signal.unwrap();
    let decoder = Arc::clone(&signal);
    let render = Arc::clone(&signal);
    drop(signal);
    let operations = measure_memory_operations(|| {
        let first = render.request();
        assert_eq!(decoder.requested(), first);
        assert_eq!(render.generation(first), None);
        decoder.publish(first, 7);
        assert_eq!(render.generation(first), Some(7));
        let second = render.request();
        assert_eq!(render.generation(second), None);
        decoder.publish(second, 8);
        assert_eq!(render.generation(first), None);
        assert_eq!(render.generation(second), Some(8));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes,
        bytes
    );
    drop(decoder);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(render);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
