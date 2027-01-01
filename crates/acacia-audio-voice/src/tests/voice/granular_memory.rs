use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn granular_storage_refuses_before_allocation_and_monitor_retains_its_reservation() {
    let clip = AudioClip::buffered(vec![0.3; 73].into(), 24_000, 1, 73, 73.0 / 24_000.0);
    let options = AudioGranularOptions::default();
    let memory = AudioMemory::default();
    let dsp = Some(AudioMemoryCategory::Dsp);
    memory.set_limit(dsp, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            Granulator::new(&clip, options, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(dsp, u64::MAX).unwrap();
    memory.admit([&clip]).unwrap();
    let sample_records = memory.usage(dsp).reserved_bytes;
    let mut generator = Granulator::new(&clip, options, &memory).unwrap();
    let bytes = memory.usage(dsp).reserved_bytes;
    assert!(bytes > size_of::<Granulator>() as u64);
    let monitor = generator.monitor();
    for _ in 0..32 {
        generator.sample(48_000, 1.0);
    }
    generator.publish();
    let status = monitor.read();
    drop(generator);
    let monitor_bytes = memory.usage(dsp).reserved_bytes;
    assert!(monitor_bytes > 0 && monitor_bytes < bytes);
    assert_eq!(monitor.read(), status);
    drop(monitor);
    assert_eq!(memory.usage(dsp).reserved_bytes, sample_records);
    memory.set_limit(dsp, bytes - 1).unwrap();
    assert!(matches!(
        Granulator::new(&clip, options, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(dsp).reserved_bytes, sample_records);
    memory.set_limit(dsp, bytes).unwrap();
    let generator = Granulator::new(&clip, options, &memory).unwrap();
    assert_eq!(memory.usage(dsp).reserved_bytes, bytes);
    drop(clip);
    assert!(memory.usage(Some(AudioMemoryCategory::Samples)).reserved_bytes > 0);
    drop(generator);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
