use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn processor_box_admission_precedes_construction_and_releases_on_factory_failure() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            build::<super::super::Gain>(&memory, || panic!("refused factory must not execute")),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    assert!(build::<super::super::Gain>(&memory, || Err(AudioError::CommandQueueFull)).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn processor_reservation_survives_prepared_control_removal() {
    let memory = AudioMemory::default();
    let processor = super::super::DspEffectConfig::Gain { gain_db: -6.0206 }
        .build(64, 2, 48000, &memory)
        .unwrap();
    let processor_bytes = memory.usage(None).reserved_bytes;
    assert!(processor_bytes >= size_of::<super::super::Gain>() as u64);
    let prepared = super::super::chain::PreparedEffect::new(processor, &memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > processor_bytes);
    let mut processor = prepared.into_effect();
    assert_eq!(memory.usage(None).reserved_bytes, processor_bytes);
    let mut samples = [1.0; 8];
    let operations =
        measure_memory_operations(|| processor.process(&mut samples, 4, 2, 48000, None));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(samples.iter().all(|sample| (*sample - 0.5).abs() < 0.00001));
    drop(processor);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
