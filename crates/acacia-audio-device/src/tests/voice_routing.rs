use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;

use acacia_audio_core::{AudioBusId, AudioError, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::{voice::preset::AudioPreset, voice::routing::VoiceSend};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        sample_rate: 1_000,
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            AudioBusConfig {
                name: "Return".into(),
                id: Some(9),
                effects: vec![AudioEffectConfig::Gain { gain_db: 6.0206 }],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 1_000, 1, 4, 0.004)
}

fn drain(engine: &mut MixerEngine, receiver: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = receiver.try_recv() {
        engine.apply_command(command).unwrap();
    }
}

#[test]
fn voice_sends_keep_effects_and_spatial_gain_on_both_sides_of_the_volume_fader() {
    let config = config();
    let (tx, rx) = crossbeam_channel::bounded(32);
    let mut state = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let options = AudioPlayOptions {
        bus: AudioBusId::from_raw(41),
        looping: true,
        volume: 0.25,
        ..Default::default()
    };
    let voice = state.play(&clip(), &options).unwrap();
    let dry_voice = state.play(&clip(), &options).unwrap();
    let gain = AudioEffectConfig::Gain { gain_db: -6.0206 };
    state
        .apply_preset(
            voice,
            &AudioPreset {
                effects: vec![gain.clone().into()],
                sends: vec![
                    VoiceSend {
                        bus: AudioBusId::from_raw(9),
                        level: 0.5,
                        tap: AudioSendTap::PreFader,
                    },
                    VoiceSend {
                        bus: AudioBusId::from_raw(9),
                        level: 0.5,
                        tap: AudioSendTap::PostFader,
                    },
                ],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        state
            .send_level(dry_voice, AudioBusId::from_raw(9), AudioSendTap::PreFader)
            .unwrap(),
        0.0
    );
    drain(&mut engine, &rx);
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1_000);
    for sample in output {
        assert!((sample - 0.625).abs() < 1e-5);
    }
    state.set_volume(voice, 0.0, AudioFade::IMMEDIATE).unwrap();
    drain(&mut engine, &rx);
    engine.render(&mut output, 4, 1, 1_000);
    for sample in output {
        assert!((sample - 0.5).abs() < 1e-5);
    }
    state.pause(voice).unwrap();
    drain(&mut engine, &rx);
    engine.render(&mut output, 4, 1, 1_000);
    assert_eq!(output, [0.0; 4]);
    state.resume(voice).unwrap();
    state
        .apply_preset(
            voice,
            &AudioPreset {
                effects: vec![gain.into()],
                sends: vec![VoiceSend {
                    bus: AudioBusId::from_raw(9),
                    level: 0.5,
                    tap: AudioSendTap::PostFader,
                }],
                ..Default::default()
            },
        )
        .unwrap();
    drain(&mut engine, &rx);
    engine.render(&mut output, 4, 1, 1_000);
    assert_eq!(output, [0.0; 4]);
    assert_eq!(
        state
            .send_level(voice, AudioBusId::from_raw(9), AudioSendTap::PostFader)
            .unwrap(),
        0.5
    );
}

#[test]
fn send_edits_validate_targets_capacity_and_queue_admission() {
    let mut config = config();
    config.buses.extend((100..110).map(|id| AudioBusConfig {
        name: id.to_string(),
        id: Some(id),
        ..Default::default()
    }));
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &config);
    let voice = state.play(&clip(), &AudioPlayOptions::default()).unwrap();
    let send = |bus, level, tap| VoiceSend {
        bus: AudioBusId::from_raw(bus),
        level,
        tap,
    };
    let preset_of = |sends| AudioPreset {
        sends,
        ..Default::default()
    };
    assert!(matches!(
        state.apply_preset(voice, &preset_of(vec![send(9, 0.5, AudioSendTap::PostFader)])),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        state
            .send_level(voice, AudioBusId::from_raw(9), AudioSendTap::PostFader)
            .unwrap(),
        0.0
    );
    rx.recv().unwrap();
    let mut eight: Vec<_> = (100..108).map(|bus| send(bus, 0.25, AudioSendTap::PreFader)).collect();
    state.apply_preset(voice, &preset_of(eight.clone())).unwrap();
    rx.recv().unwrap();
    let mut nine = eight.clone();
    nine.push(send(108, 1.0, AudioSendTap::PreFader));
    assert!(state.apply_preset(voice, &preset_of(nine)).is_err());
    assert!(
        state
            .apply_preset(voice, &preset_of(vec![send(999, 1.0, AudioSendTap::PreFader)]))
            .is_err()
    );
    assert!(
        state
            .apply_preset(voice, &preset_of(vec![send(100, f32::NAN, AudioSendTap::PreFader)]))
            .is_err()
    );
    assert!(
        state
            .apply_preset(voice, &preset_of(vec![send(100, -1.0, AudioSendTap::PreFader)]))
            .is_err()
    );
    assert!(rx.is_empty());
    eight.remove(0);
    state.apply_preset(voice, &preset_of(eight.clone())).unwrap();
    eight.push(send(108, 1.0, AudioSendTap::PreFader));
    assert!(matches!(
        state.apply_preset(voice, &preset_of(eight.clone())),
        Err(AudioError::CommandQueueFull)
    ));
    rx.recv().unwrap();
    state.apply_preset(voice, &preset_of(eight)).unwrap();
}

#[test]
fn routing_and_rendering_voice_sends_are_allocation_free() {
    let config = config();
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let voice = state
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    drain(&mut engine, &rx);
    state
        .apply_preset(
            voice,
            &AudioPreset {
                sends: vec![VoiceSend {
                    bus: AudioBusId::from_raw(9),
                    level: 0.5,
                    tap: AudioSendTap::PreFader,
                }],
                ..Default::default()
            },
        )
        .unwrap();
    let command = rx.recv().unwrap();
    let mut output = [0.0; 512];
    let operations = measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
        engine.render(&mut output, 512, 1, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    for sample in output {
        assert!((sample - 2.0).abs() < 1e-5);
    }
}

#[path = "send_automation.rs"]
mod automation;
