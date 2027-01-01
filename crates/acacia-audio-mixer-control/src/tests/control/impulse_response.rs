use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMasterConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::effects::chain::impulse_response::prepare_impulse_clip;
use acacia_audio_source_graph::MixerHost;
use acacia_core::AssetId;

fn convolution() -> AudioEffectConfig {
    AudioEffectConfig::ConvolutionReverb {
        ir: "room".into(),
        mix: 1.0,
        gain_db: 0.0,
    }
}
fn controls(capacity: usize) -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        master: AudioMasterConfig {
            effects: vec![convolution()],
            ..Default::default()
        },
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}
fn loaded(samples: &[f32], rate: u32) -> Handle<AudioClip> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            samples.into(),
            rate,
            1,
            samples.len() as u64,
            samples.len() as f64 / f64::from(rate),
        ),
    );
    handle
}
fn load_state(mixer: &AudioMixer<MixerHost>) -> &AudioEffectLoadState {
    &mixer.bus(AudioBusId::MASTER).unwrap().effects[0]
        .as_ref()
        .unwrap()
        .load_state
}

#[test]
fn pending_impulse_storage_is_admitted_before_copying_and_released_on_cancellation() {
    let (mut mixer, receiver) = controls(8);
    mixer.queue_impulse_response(AudioBusId::MASTER, 0, None);
    let memory = mixer.memory.clone();
    let baseline = memory.usage(None).reserved_bytes;
    let dsp = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
        .reserved_bytes;
    let config = convolution();
    let bytes = (size_of::<((u32, usize), PendingImpulse)>() + "room".len()) as u64;
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), dsp + bytes - 1)
        .unwrap();
    assert!(matches!(
        PendingImpulse::new(&config, &mixer.banks),
        Err(AudioError::MemoryBudget { requested, available, .. })
            if requested == bytes && available == bytes - 1
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    mixer.queue_impulse_response(AudioBusId::MASTER, 0, Some(&config));
    let AudioEffectLoadState::Failed(std::borrow::Cow::Owned(message)) = load_state(&mixer) else {
        panic!("retained load error");
    };
    let error_bytes = message.len() as u64;
    assert!(mixer.pending_impulses.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, baseline + error_bytes);
    memory
        .set_limit(
            Some(acacia_audio_core::AudioMemoryCategory::Dsp),
            dsp + bytes + error_bytes,
        )
        .unwrap();
    mixer.queue_impulse_response(AudioBusId::MASTER, 0, Some(&config));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Loading);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + bytes);
    assert_eq!(mixer.pending_impulses.len(), 1);
    mixer.queue_impulse_response(AudioBusId::MASTER, 0, None);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert!(receiver.is_empty());
}

#[test]
fn deferred_impulse_update_visits_each_slot_once_when_an_earlier_load_waits() {
    let config = AudioMixerSettings {
        master: AudioMasterConfig {
            effects: vec![
                convolution(),
                AudioEffectConfig::ConvolutionReverb {
                    ir: "ready".into(),
                    mix: 1.0,
                    gain_db: 0.0,
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    let mut mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let waiting = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&waiting);
    let ready = loaded(&[1.0], 48_000);
    let mut calls = Vec::new();
    mixer.update_impulse_responses(|path| {
        calls.push(path.to_owned());
        Ok(if path == "room" { waiting.clone() } else { ready.clone() })
    });
    assert_eq!(calls, ["room", "ready"]);
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Loading);
    assert_eq!(mixer.pending_impulses.len(), 1);
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusEffect { slot: 1, .. }
    ));
    assert!(receiver.is_empty());
    acacia_loader::engine::handle_set_loaded(
        &waiting,
        AudioClip::buffered(std::sync::Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0),
    );
    mixer.update_impulse_responses(|_| panic!("previously resolved handles are retained"));
    assert!(mixer.pending_impulses.is_empty());
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    assert!(matches!(
        receiver.try_recv().unwrap(),
        AudioCommand::SetBusEffect { slot: 0, .. }
    ));
    assert!(receiver.is_empty());
}

#[test]
fn bank_impulse_is_retained_before_its_deferred_preparation() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    let banks = fixture.banks().clone();
    let bank = banks.create("room").unwrap();
    let source = loaded(&[0.5, 0.25], 48_000);
    banks
        .insert(
            bank,
            "impulse",
            acacia_audio_bank::AudioBankAsset::try_from(&source).unwrap(),
        )
        .unwrap();
    let mut mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    mixer
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::ConvolutionReverb {
                ir: source.id().to_string(),
                mix: 1.0,
                gain_db: 0.0,
            },
        )
        .unwrap();
    drop(source);
    banks.unload(bank).unwrap();
    receiver.try_recv().unwrap();
    mixer.update_impulse_responses(|_| panic!("bank impulse must already be retained"));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    let AudioCommand::SetBusEffect {
        effect: Some(mut effect),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared impulse");
    };
    let mut signal = [1.0, 1.0, 0.0, 0.0];
    effect.processor.process(&mut signal, 2, 2, 48_000, None);
    for (actual, expected) in signal.into_iter().zip([0.5, 0.5, 0.25, 0.25]) {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn configured_impulse_waits_for_loading_then_installs_audible_convolution() {
    let (mut mixer, receiver) = controls(8);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Loading);
    assert!(receiver.is_empty());
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([0.5, 0.25]), 48_000, 1, 2, 2.0 / 48_000.0),
    );
    mixer.update_impulse_responses(|_| panic!("loading handle should be retained"));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    let AudioCommand::SetBusEffect {
        effect: Some(mut effect),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared effect command")
    };
    let mut signal = [1.0, 1.0, 0.0, 0.0];
    effect.processor.process(&mut signal, 2, 2, 48_000, None);
    for (actual, expected) in signal.into_iter().zip([0.5, 0.5, 0.25, 0.25]) {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn impulse_is_resampled_to_the_output_rate_before_preparation() {
    let (mut mixer, receiver) = controls(8);
    let handle = loaded(&[0.5, 0.5], 24_000);
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    let AudioCommand::SetBusEffect {
        effect: Some(mut effect),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared effect")
    };
    let mut signal = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    effect.processor.process(&mut signal, 5, 2, 48_000, None);
    for (actual, expected) in signal
        .into_iter()
        .zip([0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0])
    {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn missing_impulse_surfaces_an_effect_error_and_replacing_it_cancels_pending_work() {
    let (mut mixer, receiver) = controls(8);
    mixer.update_impulse_responses(|_| Err(AudioError::Decode("missing room asset".into())));
    assert!(matches!(load_state(&mixer), AudioEffectLoadState::Failed(message) if message.contains("missing room")));
    assert!(receiver.is_empty());
    mixer.set_effect(AudioBusId::MASTER, 0, Some(&convolution())).unwrap();
    mixer
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Gain { gain_db: 0.0 }))
        .unwrap();
    mixer.update_impulse_responses(|_| panic!("replaced IR must not be loaded"));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
}

#[test]
fn prepared_impulse_survives_queue_backpressure_and_keeps_parameter_edits() {
    let (mut mixer, receiver) = controls(1);
    mixer
        .set_effect_param(mixer.effect_handle(AudioBusId::MASTER, 0).unwrap(), 0, 0.5)
        .unwrap();
    let handle = loaded(&[1.0], 48_000);
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Loading);
    receiver.try_recv().unwrap();
    mixer.update_impulse_responses(|_| panic!("prepared IR must be reused"));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    let AudioCommand::SetBusEffect {
        effect: Some(effect), ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared effect")
    };
    assert_eq!(
        effect
            .effect()
            .param(0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(0.5)
    );
}

#[test]
fn completing_an_impulse_load_preserves_live_bypass() {
    let (mut mixer, receiver) = controls(8);
    mixer
        .set_effect_bypass(mixer.effect_handle(AudioBusId::MASTER, 0).unwrap(), true)
        .unwrap();
    let handle = loaded(&[0.25], 48_000);
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    let mut engine = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&AudioMixerSettings::default());
    while let Ok(command) = receiver.try_recv() {
        engine.apply_command(command).unwrap();
    }
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: acacia_audio_core::AudioVoiceId::from_raw(1),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: std::sync::Arc::from([1.0; 8]),
            clip_sample_rate: 48_000,
            clip_channels: 2,
            start: acacia_audio_mixer::command::VoiceStart::default(),
        })
        .unwrap();
    let mut output = [0.0; 8];
    engine.render(&mut output, 4, 2, 48_000);
    assert!((output[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!(engine.graph.buses[0].effects.bypass[0]);
}

#[test]
fn direct_impulse_assignment_respects_backpressure_and_cancels_pending_asset_load() {
    let (mut mixer, receiver) = controls(1);
    let slot = mixer.effect_handle(AudioBusId::MASTER, 0).unwrap();
    mixer.set_effect_param(slot, 0, 1.0).unwrap();
    let clip = loaded(&[0.5, 0.25], 48_000).get().unwrap();
    assert!(matches!(
        mixer.set_impulse_response(slot, &clip),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Loading);
    receiver.try_recv().unwrap();
    mixer.set_impulse_response(slot, &clip).unwrap();
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    mixer.update_impulse_responses(|_| panic!("direct assignment must cancel pending asset load"));
    let AudioCommand::SetBusEffect {
        effect: Some(mut effect),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared effect")
    };
    let mut signal = [1.0, 1.0, 0.0, 0.0];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        effect.processor.process(&mut signal, 2, 2, 48_000, None)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for (actual, expected) in signal.into_iter().zip([0.5, 0.5, 0.25, 0.25]) {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn direct_impulse_assignment_preserves_parameters_bypass_and_rejects_other_effects() {
    let (mut mixer, receiver) = controls(8);
    let slot = mixer.effect_handle(AudioBusId::MASTER, 0).unwrap();
    mixer.set_effect_param(slot, 0, 0.25).unwrap();
    mixer.set_effect_bypass(slot, true).unwrap();
    let clip = loaded(&[1.0], 48_000).get().unwrap();
    mixer.set_impulse_response(slot, &clip).unwrap();
    receiver.try_recv().unwrap();
    receiver.try_recv().unwrap();
    let AudioCommand::SetBusEffect {
        effect: Some(effect),
        bypass,
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("prepared effect")
    };
    assert!(bypass);
    assert_eq!(
        effect
            .effect()
            .param(0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(0.25)
    );
    let other = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    assert!(mixer.set_impulse_response(other, &clip).is_err());
    let bad = AudioClip::buffered(std::sync::Arc::from([1.0]), 0, 1, 1, 0.0);
    assert!(matches!(
        mixer.set_impulse_response(slot, &bad),
        Err(AudioError::InvalidClipMetadata)
    ));
}

#[test]
fn impulse_conversion_admits_pcm_before_resampling_and_releases_preparation() {
    let memory = acacia_audio_core::AudioMemory::default();
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), 0)
        .unwrap();
    let clip = loaded(&[0.5, 0.5], 24_000).get().unwrap();
    let prepare = || {
        prepare_impulse_clip(
            &convolution(),
            &clip,
            RenderLimits::new(8, 2),
            48_000,
            &acacia_audio_core::AudioSpeakerLayout::stereo(),
            &memory,
        )
    };
    assert!(matches!(
        prepare(),
        Err(AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Dsp),
            requested: 16,
            available: 0,
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let mut effect = prepare().unwrap();
    let mut signal = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    effect.processor.process(&mut signal, 4, 2, 48_000, None);
    assert!(signal.into_iter().all(|sample| (sample - 0.5).abs() < 1e-5));
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(effect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn impulse_conversion_matrix_is_reserved_during_pcm_admission_and_rolls_back() {
    let source = acacia_audio_core::AudioSpeakerLayout::stereo();
    let destination =
        acacia_audio_core::AudioSpeakerLayout::new(source.speakers().unwrap().iter().rev().copied().collect()).unwrap();
    let clip = AudioClip::buffered(std::sync::Arc::from([0.25; 4]), 24_000, 2, 2, 2.0 / 24_000.0)
        .with_speaker_layout(source)
        .unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), 16)
        .unwrap();
    assert!(matches!(
        prepare_impulse_clip(
            &convolution(),
            &clip,
            RenderLimits::new(8, 2),
            48_000,
            &destination,
            &memory,
        ),
        Err(AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Dsp),
            requested: 32,
            available: 0,
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).peak_bytes, 16);
}

#[test]
fn impulse_conversion_refusal_preserves_the_installed_effect_and_allows_retry() {
    let (mut mixer, receiver) = controls(8);
    let slot = mixer.effect_handle(AudioBusId::MASTER, 0).unwrap();
    mixer
        .set_impulse_response(slot, &loaded(&[0.25], 48_000).get().unwrap())
        .unwrap();
    let AudioCommand::SetBusEffect {
        effect: Some(mut original),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("installed impulse");
    };
    let memory = mixer.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    let dsp = memory
        .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
        .reserved_bytes;
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), dsp)
        .unwrap();
    let replacement = loaded(&[0.5, 0.5], 24_000).get().unwrap();
    assert!(matches!(
        mixer.set_impulse_response(slot, &replacement),
        Err(AudioError::MemoryBudget {
            requested: 16,
            available: 0,
            ..
        })
    ));
    assert!(receiver.is_empty());
    assert_eq!(load_state(&mixer), &AudioEffectLoadState::Ready);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    let mut signal = [1.0, 1.0];
    original.processor.process(&mut signal, 1, 2, 48_000, None);
    assert!(signal.into_iter().all(|sample| (sample - 0.25).abs() < 1e-5));
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    mixer.set_impulse_response(slot, &replacement).unwrap();
    let AudioCommand::SetBusEffect {
        effect: Some(mut effect),
        ..
    } = receiver.try_recv().unwrap()
    else {
        panic!("replacement impulse");
    };
    let mut signal = [1.0, 1.0];
    effect.processor.process(&mut signal, 1, 2, 48_000, None);
    assert!(signal.into_iter().all(|sample| (sample - 0.5).abs() < 1e-5));
    drop((original, effect, mixer, receiver));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
