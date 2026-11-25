use super::*;
use acacia_audio_device::processor::AudioProcessors;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_mixer::processor::shared::Shared;
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::atomic::Ordering;

#[test]
fn shared_registry_rejects_before_allocation_and_follows_its_last_owner() {
    let memory = AudioMemory::default();
    let bytes = arc_storage_bytes::<Shared<acacia_audio_device::control_host::DeviceHost>>() as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            AudioProcessors::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let mut processors = None;
    let operations = measure_memory_operations(|| {
        processors = Some(AudioProcessors::new(&memory).unwrap());
    });
    assert_eq!(operations.allocated_bytes, bytes);
    let processors = processors.unwrap();
    // Some platforms initialize their mutex backing storage on first use.
    drop(processors.lock());
    let mut other = None;
    let operations = measure_memory_operations(|| {
        other = Some(processors.clone());
        assert_eq!(other.as_ref().unwrap().lock().iter().len(), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(processors);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(other);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn runtime_registry_is_shared_with_buses_and_unregister_preserves_an_instance() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let mut audio = acacia_audio_device::AudioState::new(sender, &config);
    let mixer = acacia_audio_device::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let processors = audio.processors().unwrap().clone();
    let memory = audio.memory();
    let counts = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let descriptor = test_fixture::descriptor(&counts, &parameters);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        processors
            .lock()
            .register_dsp("preset gain", &descriptor, &memory)
    }
    .unwrap();
    let mut factory = None;
    let operations = measure_memory_operations(|| {
        factory = Some(mixer.processors().dsp("preset gain").unwrap());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let factory = factory.unwrap();
    let effect = factory.create(16, 2, 48_000, &memory).unwrap();
    drop(factory);
    let removed = processors.lock().unregister(&mut audio, id).unwrap();
    drop(removed);
    assert!(mixer.processors().dsp("preset gain").is_err());
    assert!(audio.processors().unwrap().lock().get(id).is_err());
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(effect);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn preconfigured_registry_is_preserved_and_a_different_registry_is_rejected() {
    let config = acacia_audio_mixer::config::AudioConfig::default();
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let audio = acacia_audio_device::AudioState::new(sender, &config);
    let memory = audio.memory();
    let processors = AudioProcessors::new(&memory).unwrap();
    let counts = Arc::new(test_fixture::Counters::default());
    let descriptor = test_fixture::descriptor(&counts, &[]);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        processors
            .lock()
            .register_dsp("existing", &descriptor, &memory)
    }
    .unwrap();
    audio.bind_processors(&processors).unwrap();
    audio.bind_processors(&processors).unwrap();
    let mixer = acacia_audio_device::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let different = AudioProcessors::new(&memory).unwrap();
    assert!(audio.bind_processors(&different).is_err());
    assert_eq!(mixer.processors().lock().find("existing"), Some(id));
    drop(processors);
    drop(audio);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(mixer);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}
