use super::*;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn graph_clip_box_admission_precedes_source_factory_and_failed_open_releases_storage() {
    let clip = AudioClip::buffered(vec![0.3; 73].into(), 24_000, 1, 73, 73.0 / 24_000.0);
    let memory = AudioMemory::default();
    memory
        .set_limit(None, size_of::<MixerGraphClip>() as u64 - 1)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            MixerGraphClip::with_source(&clip, 48_000, false, true, &memory, || panic!(
                "source opened without budget"
            )),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut opened = false;
    assert!(matches!(
        MixerGraphClip::with_source(&clip, 48_000, false, true, &memory, || {
            opened = true;
            Err(AudioError::CommandQueueFull)
        }),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(opened);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
