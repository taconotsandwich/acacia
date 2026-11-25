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

#[cfg(feature = "ffi")]
#[test]
fn ffi_creation_releases_the_registry_lock_before_foreign_callbacks() {
    use acacia_audio_device::ffi::processors::{
        acacia_audio_bus_add_processor, acacia_audio_processor_unregister,
        acacia_audio_voice_add_processor,
    };
    use acacia_audio_plugin_api as sdk;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioEffectHandle, StatusCode};
    use std::sync::atomic::AtomicBool;

    struct Context {
        processors: AudioProcessors,
        original: sdk::FfiAudioProcessorDescriptor,
        unlocked: Arc<AtomicBool>,
    }
    unsafe extern "C" fn create(
        context: *mut u8,
        format: *const sdk::FfiAudioProcessorFormat,
        out: *mut *mut u8,
    ) -> u8 {
        // SAFETY: the host passes the registration context, a boxed `Context`.
        let context = unsafe { &*context.cast::<Context>() };
        context.unlocked.store(
            context.processors.0.registry.try_lock().is_ok(),
            Ordering::Relaxed,
        );
        // SAFETY: the host's format and instance slot are forwarded unchanged
        // to the fixture callback with its own context.
        unsafe { context.original.create.unwrap()(context.original.context, format, out) }
    }
    unsafe extern "C" fn release(context: *mut u8) {
        // SAFETY: the host releases the boxed `Context` installed below once.
        let context = unsafe { Box::from_raw(context.cast::<Context>()) };
        // SAFETY: the fixture context is released once, with its owner.
        unsafe { context.original.release_context.unwrap()(context.original.context) };
    }
    for on_voice in [false, true] {
        let config = acacia_audio_mixer::config::AudioConfig::default();
        let (sender, _receiver) = crossbeam_channel::bounded(16);
        let mut audio = acacia_audio_device::AudioState::new(sender, &config);
        let mixer = acacia_audio_device::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let clip = acacia_audio_core::AudioClip::buffered(
            Arc::from([0.0; 8]),
            48_000,
            2,
            4,
            4.0 / 48_000.0,
        );
        let voice = audio
            .play(
                &clip,
                &acacia_audio_mixer::state::options::PlayOptions::default(),
            )
            .unwrap();
        let processors = audio.processors().unwrap().clone();
        let counts = Arc::new(test_fixture::Counters::default());
        let unlocked = Arc::new(AtomicBool::new(false));
        let parameters = test_fixture::parameters();
        let mut descriptor = test_fixture::descriptor(&counts, &parameters);
        descriptor.processor.context = Box::into_raw(Box::new(Context {
            processors: processors.clone(),
            original: descriptor.processor,
            unlocked: unlocked.clone(),
        }))
        .cast();
        descriptor.processor.create = Some(create);
        descriptor.processor.release_context = Some(release);
        // SAFETY: the wrapped fixture descriptor follows the SDK contract.
        let id = unsafe {
            processors
                .lock()
                .register_dsp("reentrant", &descriptor, &audio.memory())
        }
        .unwrap();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(audio);
        world.insert_resource(mixer);
        world.insert_resource(processors);
        enter_world(&mut world, |_| {
            let mut effect = FfiAudioEffectHandle {
                generation: 999,
                target_id: 999,
                slot: 999,
                target_kind: 99,
            };
            let status = if on_voice {
                acacia_audio_voice_add_processor(voice.0, id.0, Out::from(&mut effect))
            } else {
                acacia_audio_bus_add_processor(0, id.0, Out::from(&mut effect))
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(unlocked.load(Ordering::Relaxed));
            assert_eq!(acacia_audio_processor_unregister(id.0), StatusCode::Ok);
        })
        .expect("no world is bound");
    }
}
