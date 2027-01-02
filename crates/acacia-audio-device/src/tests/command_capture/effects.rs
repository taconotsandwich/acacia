use crate::AudioMixer;
use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedAudioCommand;
use acacia_audio_capture::RecordedPreparedCommand;
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::RenderLimits;
#[cfg(feature = "convolution")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator};
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::{voice::preset::AudioEffectPreset, voice::preset::AudioPreset, voice::routing::VoiceSend};

use super::*;
use acacia_audio_mixer::effects::chain::EffectChainInternal;
use acacia_audio_mixer::effects::chain::preparation::PreparedEffectInternal;

#[test]
fn bus_presets_capture_and_replay_effects_sends_modulation_and_removal() {
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: ["dry", "wet"]
            .into_iter()
            .map(|name| acacia_audio_mixer::config::AudioBusConfig {
                name: name.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let dry = mixer.find_bus("dry").unwrap();
    let wet = mixer.find_bus("wet").unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .play(&clip(), &AudioPlayOptions { bus: dry, ..looping() })
        .unwrap();
    run.render(39);
    mixer
        .apply_preset(
            dry,
            &AudioPreset {
                effects: vec![
                    AudioEffectConfig::Delay {
                        time_ms: 1.0,
                        feedback: 0.3,
                        mix: 0.5,
                    }
                    .into(),
                ],
                sends: vec![VoiceSend {
                    bus: wet,
                    level: 0.25,
                    tap: AudioSendTap::PostFader,
                }],
                modulators: vec![Some(AudioModulator::Random {
                    seed: 913,
                    rate_hz: 31.0,
                    min: 0.2,
                    max: 0.8,
                    target: AudioModulationTarget::Volume,
                    combination: AudioModulationCombination::Multiply,
                })],
            },
        )
        .unwrap();
    run.render(739);
    mixer.apply_preset(dry, &AudioPreset::default()).unwrap();
    run.render(271);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log.clone(), &[3, 61, 103]), run.samples);
    let mut invalid = log;
    for record in &mut invalid.commands {
        if let RecordedAudioCommand::Prepared { command } = &mut record.command
            && let RecordedPreparedCommand::SetBusPreset { send_capacity, .. } = command.as_mut()
        {
            *send_capacity = usize::MAX;
            break;
        }
    }
    assert!(AudioCommandReplay::new(invalid, &AudioMemory::default()).is_err());
}

#[test]
fn replay_effect_preparation_uses_supplied_memory_and_releases_refused_work() {
    use acacia_audio_mixer::effects::chain::PreparedEffect;
    let source_memory = acacia_audio_core::AudioMemory::default();
    let original = PreparedEffect::from_config(
        &AudioEffectConfig::Gain { gain_db: -3.0 },
        RenderLimits::new(64, 2),
        48000,
        &source_memory,
    )
    .unwrap();
    let borrowed = acacia_audio_capture::effects::BorrowedEffect::capture(&original).unwrap();
    let record: acacia_audio_capture::RecordedEffect =
        serde_json::from_value(serde_json::to_value(borrowed).unwrap()).unwrap();
    let source_bytes = source_memory.usage(None).reserved_bytes;
    let memory = acacia_audio_core::AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    assert!(matches!(
        record.clone().prepare(&memory),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(source_memory.usage(None).reserved_bytes, source_bytes);
    memory.set_limit(None, u64::MAX).unwrap();
    let restored = record.prepare(&memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > 0);
    assert_eq!(
        acacia_audio_effects::engine::float_value(&restored.effect().param(0).unwrap()),
        Some(-3.0)
    );
    drop(original);
    assert_eq!(source_memory.usage(None).reserved_bytes, 0);
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(restored);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

fn looping() -> AudioPlayOptions {
    AudioPlayOptions {
        looping: true,
        ..Default::default()
    }
}

fn points(first: f32, last: f32) -> [AudioAutomationPoint; 2] {
    [
        AudioAutomationPoint {
            dsp_sample: 100,
            value: first,
            shape: CurveShape::Linear,
        },
        AudioAutomationPoint {
            dsp_sample: 6000,
            value: last,
            shape: CurveShape::Linear,
        },
    ]
}

#[test]
fn command_capture_replay_rebuilds_every_builtin_voice_effect_and_parameter_edits() {
    for &kind in AudioEffectKind::ALL {
        let Ok(config) = AudioEffectConfig::for_kind(kind) else {
            continue;
        };
        #[cfg(feature = "convolution")]
        let config = match config {
            AudioEffectConfig::ConvolutionReverb { mix, gain_db, .. } => AudioEffectConfig::ConvolutionReverb {
                ir: "builtin-preset-room".into(),
                mix,
                gain_db,
            },
            config => config,
        };
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let voice = run
            .audio
            .play(
                &clip(),
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: looping(),
                    preset: Some(AudioPreset {
                        effects: vec![config.clone().into()],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        #[cfg(feature = "convolution")]
        run.audio.update_impulse_responses(|_| {
            let impulse = acacia_loader::Handle::new(acacia_core::AssetId::new());
            acacia_loader::engine::handle_set_loading(&impulse);
            acacia_loader::engine::handle_set_loaded(
                &impulse,
                AudioClip::buffered(std::sync::Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0),
            );
            Ok(impulse)
        });
        run.render(111);
        let handle = run.audio.effect_handle(voice, 0).unwrap();
        let (min, max, default) =
            acacia_audio_effects::engine::float_bounds(&acacia_audio_effects::engine::effect_params(kind)[0]).unwrap();
        let value = (default * 0.8 + min * 0.2).clamp(min, max);
        run.audio.set_effect_param(handle, 0, value).unwrap();
        run.render(301);
        run.audio.remove_effect(handle).unwrap();
        let handle = run.audio.add_effect(voice, &config).unwrap();
        run.audio.set_effect_bypass(handle, true).unwrap();
        run.render(17);
        run.audio.set_effect_bypass(handle, false).unwrap();
        run.render(4096);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0, "{kind:?}");
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.001), "{kind:?}");
        assert_eq!(replay(log, &[3, 71, 1009]), run.samples, "{kind:?}");
    }
}

#[test]
fn command_capture_replay_preserves_preset_replacement_and_sparse_chain_order() {
    use acacia_audio_mixer::effects::chain::EffectChain;
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let configs = [
        AudioEffectConfig::Distortion {
            drive_db: 12.0,
            mix: 0.8,
            output_db: -6.0,
        },
        AudioEffectConfig::Pan { pan: 0.1 },
        AudioEffectConfig::Gain { gain_db: -8.0 },
    ];
    let mut chain = EffectChain::from_config(
        &configs,
        RenderLimits::new(64, 2),
        48000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    chain.install(1, None);
    chain.order.move_to(2, 0).unwrap();
    run.audio
        .try_send(AudioCommand::PlayOscillator {
            voice_id: AudioVoiceId::from_raw(42),
            oscillator: AudioOscillatorOptions::default(),
            start: VoiceStart {
                effects: chain,
                ..Default::default()
            },
        })
        .unwrap();
    let voice = run.audio.play(&clip(), &looping()).unwrap();
    run.render(128);
    let preset = AudioPreset {
        effects: configs.iter().cloned().map(AudioEffectPreset::from).collect(),
        ..Default::default()
    };
    run.audio.apply_preset(voice, &preset).unwrap();
    let effect = run.audio.effect_handle(voice, 2).unwrap();
    run.audio.move_effect(effect, 0).unwrap();
    run.render(193);
    run.audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    run.render(97);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log.clone(), &[17, 300]), run.samples);
    let mut invalid = log;
    let RecordedAudioCommand::Playback { playback } = &mut invalid.commands[0].command else {
        panic!("playback")
    };
    playback.start.effects.order = vec![2, 2];
    assert!(AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_replay_tracks_automation_modulator_restarts_and_live_time_stretch() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &looping()).unwrap();
    let volume = run
        .audio
        .schedule_automation(AudioAutomationTarget::VoiceGain(voice), &points(0.2, 0.8))
        .unwrap();
    let modulation = AudioModulator::Random {
        seed: 789,
        rate_hz: 31.0,
        min: 0.4,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    run.audio
        .apply_preset(
            voice,
            &AudioPreset {
                modulators: vec![Some(modulation)],
                ..Default::default()
            },
        )
        .unwrap();
    let modulator = run.audio.modulator_handle(voice, 0).unwrap().unwrap();
    run.render(173);
    run.audio.set_tempo(voice, 0.75).unwrap();
    run.audio
        .schedule_automation(AudioAutomationTarget::VoiceTransposition(voice), &points(-3.0, 4.0))
        .unwrap();
    run.render(4096);
    run.audio.restart_modulator(modulator).unwrap();
    run.audio.set_tempo(voice, 1.25).unwrap();
    run.audio.cancel_automation(volume).unwrap();
    run.render(2191);
    run.audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    run.render(129);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log, &[31, 600, 7]), run.samples);
}

#[test]
fn command_capture_replay_tracks_bus_effect_edits_and_voice_effect_automation() {
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut run = Run::configured(config.clone());
    let mut buses = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &looping()).unwrap();
    let effect = run
        .audio
        .add_effect(voice, &AudioEffectConfig::Gain { gain_db: -2.0 })
        .unwrap();
    run.audio
        .schedule_automation(
            AudioAutomationTarget::EffectParameter {
                effect,
                parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
            },
            &points(-3.0, -12.0),
        )
        .unwrap();
    let bus = buses
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::Delay {
                time_ms: 1.0,
                feedback: 0.3,
                mix: 0.5,
            },
        )
        .unwrap();
    run.render(512);
    buses.set_effect_param(bus, 0, 0.7).unwrap();
    run.render(117);
    buses.remove_effect(bus).unwrap();
    run.audio.set_effect_param(effect, 0, -5.0).unwrap();
    run.render(257);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log, &[19, 201]), run.samples);
}

#[cfg(feature = "convolution")]
#[test]
fn command_capture_replay_owns_resampled_impulses_and_preserves_reload_automation() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &looping()).unwrap();
    let effect = run
        .audio
        .add_effect(
            voice,
            &AudioEffectConfig::ConvolutionReverb {
                ir: String::new(),
                mix: 1.0,
                gain_db: 0.0,
            },
        )
        .unwrap();
    run.audio
        .schedule_automation(
            AudioAutomationTarget::EffectParameter {
                effect,
                parameter: acacia_audio_effects::effects::params::AudioConvolutionReverbParam::GainDb.into(),
            },
            &points(-1.0, -16.0),
        )
        .unwrap();
    let first = AudioClip::buffered(vec![0.25, -0.5, 0.75, 0.5].into(), 24000, 1, 4, 4.0 / 24000.0);
    run.audio.set_impulse_response(effect, &first).unwrap();
    run.render(193);
    let second = AudioClip::buffered(vec![0.75, 0.0, -0.4, 0.2].into(), 48000, 1, 4, 4.0 / 48000.0);
    run.audio.set_impulse_response(effect, &second).unwrap();
    run.render(7000);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    drop(first);
    drop(second);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 311]), expected);
    let mut invalid = log;
    for record in &mut invalid.commands {
        if let RecordedAudioCommand::Prepared { command } = &mut record.command
            && let RecordedPreparedCommand::SetEffect {
                effect: Some(effect), ..
            } = command.as_mut()
            && let Some(impulse) = &mut effect.preparation.impulse
        {
            impulse.channels = 0;
        }
    }
    assert!(AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err());
}
