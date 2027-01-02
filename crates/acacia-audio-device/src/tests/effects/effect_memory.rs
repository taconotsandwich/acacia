use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::effects::chain::EffectChain;
#[cfg(test)]
use acacia_audio_mixer::effects::chain::PreparedEffect;
#[cfg(feature = "convolution")]
use acacia_audio_mixer::effects::chain::preparation::EffectImpulse;
use acacia_audio_mixer::effects::chain::preparation::EffectPreparation;
use acacia_audio_mixer::effects::chain::preparation::PreparedEffectInternal;
#[cfg(feature = "convolution")]
use acacia_audio_mixer::effects::chain::preparation::RetainedPreparation;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn gain() -> AudioEffectConfig {
    AudioEffectConfig::Gain { gain_db: -6.0 }
}

#[test]
fn effect_parameter_storage_refuses_before_allocation_and_releases_with_controls() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let processor = gain()
        .build(64, 2, 48000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedEffect::new(processor, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let effect = PreparedEffect::new(
        gain()
            .build(64, 2, 48000, &acacia_audio_core::AudioMemory::default())
            .unwrap(),
        &memory,
    )
    .unwrap();
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    let processor = effect.into_effect();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(
        acacia_audio_effects::engine::float_value(&processor.param(0).unwrap()),
        Some(-6.0)
    );
}

#[test]
fn effect_recipe_refuses_before_construction_and_releases_partial_chain() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let limits = RenderLimits::new(64, 2);
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedEffect::from_config(&gain(), limits, 48000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let effect = PreparedEffect::from_config(&gain(), limits, 48000, &memory).unwrap();
    let one = memory.usage(None).reserved_bytes;
    assert!(one > size_of::<EffectPreparation>() as u64);
    drop(effect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, 2 * one - 1).unwrap();
    assert!(matches!(
        EffectChain::from_config(&[gain(), gain()], limits, 48000, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_effect_admission_preserves_bus_voice_and_preset_controls() {
    use crate::{AudioMixer, AudioState};
    use acacia_audio_core::AudioBusId;
    use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
    use acacia_audio_voice::voice::preset::AudioPreset;
    let config = AudioMixerSettings {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 2,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([1.0; 8]), 48000, 1, 8, 8.0 / 48000.0);
    let voice = state
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    drop(rx.try_recv().unwrap());
    let memory = state.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let preset = AudioPreset {
        effects: vec![gain().into()],
        ..Default::default()
    };
    assert!(matches!(
        state.add_effect(voice, &gain()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(matches!(
        mixer.add_effect(AudioBusId::MASTER, &gain()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(matches!(
        state.apply_preset(voice, &preset),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(state.effect_count(voice).unwrap(), 0);
    assert_eq!(mixer.effect_count(AudioBusId::MASTER).unwrap(), 0);
    assert!(rx.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let effect = state.add_effect(voice, &gain()).unwrap();
    assert!(memory.usage(None).reserved_bytes > retained);
    drop(rx.try_recv().unwrap());
    assert!(memory.usage(None).reserved_bytes > retained);
    state.remove_effect(effect).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(rx.try_recv().unwrap());
}

#[cfg(feature = "convolution")]
#[test]
fn retained_impulse_replacement_requires_overlap_and_preserves_old_samples() {
    let memory = AudioMemory::default();
    let config = AudioEffectConfig::ConvolutionReverb {
        ir: "impulse:".repeat(128),
        mix: 1.0,
        gain_db: 0.0,
    };
    memory.set_limit(None, size_of::<EffectPreparation>() as u64).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            RetainedPreparation::from_config(&config, RenderLimits::new(64, 2), 48000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut recipe = RetainedPreparation::from_config(&config, RenderLimits::new(64, 2), 48000, &memory).unwrap();
    let metadata = memory.usage(None).reserved_bytes;
    let original = [0.5; 32];
    recipe.set_impulse(&original, 1).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let replacement = [0.25; 48];
    memory
        .set_limit(None, retained + size_of_val(&replacement) as u64 - 1)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            recipe.set_impulse(&replacement, 1),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(recipe.impulse.as_ref().unwrap().samples, original);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory
        .set_limit(None, retained + size_of_val(&replacement) as u64)
        .unwrap();
    recipe.set_impulse(&replacement, 1).unwrap();
    assert_eq!(
        memory.usage(None).peak_bytes,
        retained + size_of_val(&replacement) as u64
    );
    assert_eq!(
        memory.usage(None).reserved_bytes,
        metadata + size_of_val(&replacement) as u64
    );
    assert_eq!(recipe.impulse.as_ref().unwrap().samples, replacement);
    drop(recipe);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "convolution")]
#[test]
fn transferred_effect_recipe_accounts_retained_capacities() {
    let memory = AudioMemory::default();
    let mut ir = String::with_capacity(128);
    ir.push_str("room");
    let mut samples = Vec::with_capacity(512);
    samples.extend_from_slice(&[1.0, 0.5]);
    let bytes = size_of::<EffectPreparation>() + ir.capacity() + samples.capacity() * size_of::<f32>();
    let recipe = RetainedPreparation::from_owned(
        EffectPreparation {
            config: AudioEffectConfig::ConvolutionReverb {
                ir,
                mix: 1.0,
                gain_db: 0.0,
            },
            max_frames: 64,
            channels: 2,
            sample_rate: 48000,
            impulse: Some(EffectImpulse { samples, channels: 1 }),
        },
        &memory,
    )
    .unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes as u64);
    drop(recipe);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
