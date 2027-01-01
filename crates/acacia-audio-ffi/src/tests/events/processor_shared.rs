use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::processor::AudioProcessors;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[test]
fn ffi_creation_releases_the_registry_lock_before_foreign_callbacks() {
    use crate::device::processors::{
        acacia_audio_bus_add_processor, acacia_audio_processor_unregister, acacia_audio_voice_add_processor,
    };
    use crate::ffi_types::FfiAudioEffectHandle;
    use acacia_audio_plugin_api as sdk;
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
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
        context
            .unlocked
            .store(context.processors.0.registry.try_lock().is_ok(), Ordering::Relaxed);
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
        let config = acacia_audio_mixer::config::AudioMixerSettings::default();
        let (sender, _receiver) = crossbeam_channel::bounded(16);
        let mut audio = acacia_audio_device::AudioState::new(sender, &config);
        let mixer = acacia_audio_device::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let clip = acacia_audio_core::AudioClip::buffered(Arc::from([0.0; 8]), 48_000, 2, 4, 4.0 / 48_000.0);
        let voice = audio
            .play(&clip, &acacia_audio_mixer::state::options::AudioPlayOptions::default())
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
                .register_effect("reentrant", &descriptor, &audio.memory())
        }
        .unwrap();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(audio.into_audio());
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
                acacia_audio_voice_add_processor(voice.raw(), id.0, Out::from(&mut effect))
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
