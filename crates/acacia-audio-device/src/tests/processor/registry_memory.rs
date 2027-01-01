use crate::AudioState;
use crate::processor::AudioProcessorRegistry;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_benchmark_support::audio_processor_fixture::{Counters, descriptor, parameters, spatial_descriptor};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{Arc, atomic::Ordering};

#[test]
fn processor_registry_storage_is_charged_and_exported_factory_keeps_its_own_lease() {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    let mut registry = AudioProcessorRegistry::default();
    let mut id = None;
    let operations = measure_memory_operations(|| {
        // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
        id = Some(unsafe { registry.register_effect("gain", &descriptor, &memory) }.unwrap());
    });
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(retained - baseline, operations.allocated_bytes);
    let id = id.unwrap();
    let factory = registry.get(id).unwrap().clone();
    let operations = measure_memory_operations(|| drop(registry.unregister(&mut audio, id).unwrap()));
    assert_eq!(
        retained - memory.usage(None).reserved_bytes,
        operations.deallocated_bytes
    );
    assert_eq!(registry.iter().len(), 0);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    assert!(memory.usage(None).reserved_bytes > baseline);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn processor_registry_growth_refuses_before_adopting_context_and_preserves_old_entries() {
    let memory = acacia_audio_core::AudioMemory::default();
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let mut registry = AudioProcessorRegistry::default();
    for name in ["one", "two"] {
        let descriptor = descriptor(&counts, &parameters);
        // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
        unsafe { registry.register_effect(name, &descriptor, &memory) }.unwrap();
    }
    let descriptor = descriptor(&counts, &parameters);
    let retained = memory.usage(None).reserved_bytes;
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, retained).unwrap();
        let operations = measure_memory_operations(|| {
            // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
            let result = unsafe { registry.register_effect("three", &descriptor, &memory) };
            assert!(matches!(
                result,
                Err(acacia_audio_core::AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        assert_eq!(counts.released.load(Ordering::Relaxed), 0);
        assert_eq!(registry.iter().len(), 2);
        assert!(registry.find("one").is_some());
        assert!(registry.find("two").is_some());
        assert!(registry.find("three").is_none());
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let operations = measure_memory_operations(|| {
        // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
        unsafe { registry.register_effect("three", &descriptor, &memory) }.unwrap();
    });
    assert_eq!(
        memory.usage(None).reserved_bytes - retained,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    drop(registry);
    assert_eq!(counts.released.load(Ordering::Relaxed), 3);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn native_spatial_registration_prepares_both_tables_before_context_adoption() {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let counts = Arc::new(Counters::default());
    let mut registry = AudioProcessorRegistry::default();
    let descriptor = spatial_descriptor(&counts);
    let mut id = None;
    let operations = measure_memory_operations(|| {
        // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
        let registered = unsafe { registry.register_spatializer(&mut audio, "native", &descriptor) };
        id = Some(registered.unwrap());
    });
    let needed = memory.usage(None).reserved_bytes - baseline;
    assert_eq!(needed, operations.allocated_bytes);
    drop(registry.unregister(&mut audio, id.unwrap()).unwrap());
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let descriptor = spatial_descriptor(&counts);
    for allowance in [0, needed / 2, needed - 1] {
        memory.set_limit(None, baseline + allowance).unwrap();
        let operations = measure_memory_operations(|| {
            // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
            let result = unsafe { registry.register_spatializer(&mut audio, "native", &descriptor) };
            assert!(matches!(
                result,
                Err(acacia_audio_core::AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        assert_eq!(counts.released.load(Ordering::Relaxed), 1);
        assert_eq!(registry.iter().len(), 0);
        assert!(
            audio
                .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("native")))
                .is_err()
        );
    }
    memory.set_limit(None, baseline + needed).unwrap();
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe { registry.register_spatializer(&mut audio, "native", &descriptor) }.unwrap();
    assert!(audio.has_native_spatializer(id, "native"));
    drop(registry.unregister(&mut audio, id).unwrap());
    assert_eq!(counts.released.load(Ordering::Relaxed), 2);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}
