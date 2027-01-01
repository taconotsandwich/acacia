use crate::AudioState;
use crate::processor::AudioProcessorRegistry;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::processor::registry::AudioProcessorKind;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_benchmark_support::audio_processor_fixture::{Counters, descriptor, parameters, spatial_descriptor};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{Arc, atomic::Ordering};

#[test]
fn registration_rejection_retains_context_and_ids_survive_world_restarts() {
    let counts = Arc::new(Counters::default());
    let memory = acacia_audio_core::AudioMemory::default();
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    let mut registry = AudioProcessorRegistry::default();
    // SAFETY: the descriptor and its callbacks follow the SDK contract.
    let first = unsafe { registry.register_effect("gain", &descriptor, &memory) }.unwrap();
    assert_eq!(registry.find("gain"), Some(first));
    assert_eq!(registry.get(first).unwrap().kind(), AudioProcessorKind::Effect);
    for name in ["gain", "", " ", "bad\0name"] {
        // SAFETY: the descriptor and its callbacks follow the SDK contract.
        assert!(unsafe { registry.register_effect(name, &descriptor, &memory) }.is_err());
    }
    assert_eq!(registry.iter().len(), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(registry);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);

    let descriptor = acacia_benchmark_support::audio_processor_fixture::descriptor(&counts, &parameters);
    let mut registry = AudioProcessorRegistry::default();
    // SAFETY: the descriptor and its callbacks follow the SDK contract.
    let second = unsafe { registry.register_effect("gain", &descriptor, &memory) }.unwrap();
    assert!(second > first);
    assert!(registry.get(first).is_err());
    drop(registry);
    assert_eq!(counts.released.load(Ordering::Relaxed), 2);
}

#[test]
fn unregister_blocks_future_spatial_uses_but_preserves_queued_and_live_renderers() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let mut registry = AudioProcessorRegistry::default();
    let counts = Arc::new(Counters::default());
    // SAFETY: the descriptor and its callbacks follow the SDK contract.
    let id = unsafe { registry.register_spatializer(&mut audio, "native", &spatial_descriptor(&counts)) }.unwrap();
    audio
        .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("native")))
        .unwrap();
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        registry.get(id).unwrap().live_instances(),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
    assert!(audio.register_spatializer("native", |_| unreachable!()).is_err());
    drop(registry.unregister(&mut audio, id).unwrap());
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    assert!(registry.get(id).is_err());
    assert!(
        audio
            .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("native")))
            .is_err()
    );
    assert!(
        audio
            .play(
                &clip,
                &AudioPlayOptions {
                    spatializer: Some(acacia_audio_spatial::AudioSpatializer::new("native")),
                    ..Default::default()
                }
            )
            .is_err()
    );
    // The removed default must fall back to the configured spatializer.
    audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    assert_eq!(
        counts.created.load(Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
    audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
    let mut commands = receiver.try_iter().collect::<Vec<_>>().into_iter();
    let mut output = [0.0; 64];
    let operations = measure_memory_operations(|| {
        for command in commands.by_ref() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut output, 32, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 0);
    engine.drain_reclaims();
    assert_eq!(
        counts.destroyed.load(Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn spatial_name_conflicts_and_invalid_descriptors_never_take_context_ownership() {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &config);
    audio.register_spatializer("rust", |_| unreachable!()).unwrap();
    let mut registry = AudioProcessorRegistry::default();
    let counts = Arc::new(Counters::default());
    let mut descriptor = spatial_descriptor(&counts);
    for name in ["panning", "hrtf", "rust", " ", "bad\0name"] {
        // SAFETY: the descriptor and its callbacks follow the SDK contract.
        assert!(unsafe { registry.register_spatializer(&mut audio, name, &descriptor) }.is_err());
    }
    descriptor.processor.abi_version += 1;
    // SAFETY: the descriptor and its callbacks follow the SDK contract.
    assert!(unsafe { registry.register_spatializer(&mut audio, "native", &descriptor) }.is_err());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    assert_eq!(registry.iter().len(), 0);
    descriptor.processor.abi_version -= 1;
    // SAFETY: the descriptor and its callbacks follow the SDK contract.
    let id = unsafe { registry.register_spatializer(&mut audio, "native", &descriptor) }.unwrap();
    assert!(registry.get(id).unwrap().effect().is_err());
    drop(registry.unregister(&mut audio, id).unwrap());
    assert!(registry.unregister(&mut audio, id).is_err());
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    audio.register_spatializer("native", |_| unreachable!()).unwrap();
}
