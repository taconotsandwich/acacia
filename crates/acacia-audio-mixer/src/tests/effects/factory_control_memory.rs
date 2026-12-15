use acacia_audio_core::AudioMemory;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn processor_reservation_survives_prepared_control_removal() {
    let memory = AudioMemory::default();
    let processor = acacia_audio_effects::effects::AudioEffectConfig::Gain { gain_db: -6.0206 }
        .build(64, 2, 48000, &memory)
        .unwrap();
    let processor_bytes = memory.usage(None).reserved_bytes;
    assert!(processor_bytes >= size_of::<acacia_audio_effects::effects::Gain>() as u64);
    let prepared = crate::effects::chain::PreparedEffect::new(processor, &memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > processor_bytes);
    let mut processor = prepared.into_effect();
    assert_eq!(memory.usage(None).reserved_bytes, processor_bytes);
    let mut samples = [1.0; 8];
    let operations = measure_memory_operations(|| processor.process(&mut samples, 4, 2, 48000, None));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(samples.iter().all(|sample| (*sample - 0.5).abs() < 0.00001));
    drop(processor);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
