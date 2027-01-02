use crate::*;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, AudioVoiceId, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_loader::Handle;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    commands: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
    old: AudioEffect,
}

impl Harness {
    fn new() -> Self {
        let config = AudioMixerSettings {
            sample_rate: 1_000,
            buffer_size: 64,
            mix_layout: Some(AudioSpeakerLayout::mono()),
            ..Default::default()
        };
        let (tx, commands) = crossbeam_channel::bounded(1);
        let mut audio = AudioState::new(tx, &config);
        let voice = audio
            .play(
                &super::clip(),
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: AudioPlayOptions {
                        looping: true,
                        ..Default::default()
                    },
                    preset: Some(AudioPreset {
                        effects: vec![AudioEffectConfig::Gain { gain_db: -6.0206 }.into()],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        let old = audio.effect_handle(voice, 0).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.apply_command(commands.recv().unwrap()).unwrap();
        Self {
            audio,
            engine,
            commands,
            voice,
            old,
        }
    }

    fn assert_original(&mut self) {
        assert!(self.audio.effect(self.old).is_some());
        assert_eq!(self.audio.effect_count(self.voice).unwrap(), 1);
        let mut output = [0.0; 64];
        self.engine.render(&mut output, 64, 1, 1_000);
        assert!(output.iter().all(|value| (*value - 0.5).abs() < 1e-5));
    }
}

fn preset(names: &[&str]) -> AudioPreset {
    AudioPreset {
        effects: names
            .iter()
            .map(|name| {
                AudioEffectConfig::ConvolutionReverb {
                    ir: (*name).into(),
                    mix: 1.0,
                    gain_db: 0.0,
                }
                .into()
            })
            .collect(),
        ..Default::default()
    }
}

fn impulse() -> Handle<AudioClip> {
    let handle = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([0.25]), 1_000, 1, 1, 0.001),
    );
    handle
}

#[test]
fn missing_preset_assets_preserve_the_existing_chain_and_rendered_audio() {
    let mut h = Harness::new();
    h.audio.apply_preset(h.voice, &preset(&["missing"])).unwrap();
    assert!(h.commands.is_empty());
    assert_eq!(h.audio.preset_load_state(h.voice), Some(&AudioEffectLoadState::Loading));
    h.assert_original();
    h.audio
        .update_impulse_responses(|_| Err(AudioError::Decode("missing asset".into())));
    assert!(h.commands.is_empty());
    assert!(
        matches!(h.audio.preset_load_state(h.voice), Some(AudioEffectLoadState::Failed(error)) if error.contains("missing asset"))
    );
    h.assert_original();
}

#[test]
fn partial_preset_loading_installs_nothing_and_failure_releases_prepared_effects() {
    let mut h = Harness::new();
    let first = impulse();
    let second = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&second);
    h.audio.apply_preset(h.voice, &preset(&["first", "second"])).unwrap();
    h.audio
        .update_impulse_responses(|name| Ok(if name == "first" { first.clone() } else { second.clone() }));
    assert!(h.commands.is_empty());
    h.assert_original();
    acacia_loader::engine::handle_set_failed(
        &second,
        std::sync::Arc::new(acacia_loader::AssetError::Deserialize("bad impulse".into())),
    );
    h.audio
        .update_impulse_responses(|_| panic!("resolved handles remain owned by the request"));
    assert!(matches!(
        h.audio.preset_load_state(h.voice),
        Some(AudioEffectLoadState::Failed(_))
    ));
    assert!(h.commands.is_empty());
    h.assert_original();
}

#[test]
fn prepared_preset_survives_queue_pressure_and_installs_in_one_command() {
    let mut h = Harness::new();
    h.audio.apply_preset(h.voice, &preset(&["room"])).unwrap();
    h.audio.set_volume(h.voice, 1.0, AudioFade::IMMEDIATE).unwrap();
    let room = impulse();
    h.audio.update_impulse_responses(|_| Ok(room.clone()));
    assert_eq!(h.audio.preset_load_state(h.voice), Some(&AudioEffectLoadState::Loading));
    h.assert_original();
    h.engine.apply_command(h.commands.recv().unwrap()).unwrap();
    h.audio
        .update_impulse_responses(|_| panic!("prepared effect must be retained for retry"));
    assert_eq!(h.audio.preset_load_state(h.voice), Some(&AudioEffectLoadState::Ready));
    assert!(h.audio.effect(h.old).is_none());
    let command = h.commands.recv().unwrap();
    assert!(matches!(&command, AudioCommand::SetVoicePreset { effects, .. } if effects.slots[0].is_some()));
    assert!(h.commands.is_empty());
    let mut output = [0.0; 64];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut output, 64, 1, 1_000);
    });
    assert_eq!(
        operations,
        acacia_benchmark_support::counting_alloc::MemoryOperations::default()
    );
    for _ in 0..16 {
        h.engine.render(&mut output, 64, 1, 1_000);
    }
    assert!(output.iter().all(|value| (*value - 0.25).abs() < 1e-4));
}

#[test]
fn newer_presets_and_changed_effect_targets_cannot_install_stale_requests() {
    let mut h = Harness::new();
    h.audio.apply_preset(h.voice, &preset(&["old"])).unwrap();
    h.audio.apply_preset(h.voice, &AudioPreset::default()).unwrap();
    h.engine.apply_command(h.commands.recv().unwrap()).unwrap();
    h.audio
        .update_impulse_responses(|_| panic!("new preset cancels the old request"));
    assert!(h.commands.is_empty());
    assert_eq!(h.audio.effect_count(h.voice).unwrap(), 0);

    h.audio.apply_preset(h.voice, &preset(&["room"])).unwrap();
    h.audio
        .add_effect(h.voice, &AudioEffectConfig::Gain { gain_db: -6.0 })
        .unwrap();
    h.engine.apply_command(h.commands.recv().unwrap()).unwrap();
    let current = h.audio.effect_handle(h.voice, 0).unwrap();
    h.audio
        .update_impulse_responses(|_| panic!("stale target is rejected before asset resolution"));
    assert!(matches!(
        h.audio.preset_load_state(h.voice),
        Some(AudioEffectLoadState::Failed(_))
    ));
    assert!(h.audio.effect(current).is_some());
    assert!(h.commands.is_empty());
}

#[test]
fn reordering_the_chain_alone_cancels_a_loading_preset() {
    let mut h = Harness::new();
    let added = h
        .audio
        .add_effect(h.voice, &AudioEffectConfig::Gain { gain_db: -6.0 })
        .unwrap();
    h.engine.apply_command(h.commands.recv().unwrap()).unwrap();
    h.audio.apply_preset(h.voice, &preset(&["room"])).unwrap();
    h.audio.move_effect(added, 0).unwrap();
    h.engine.apply_command(h.commands.recv().unwrap()).unwrap();

    h.audio
        .update_impulse_responses(|_| panic!("a reordered chain is rejected before asset resolution"));

    assert!(matches!(
        h.audio.preset_load_state(h.voice),
        Some(AudioEffectLoadState::Failed(error)) if error.contains("preset target changed")
    ));
    assert_eq!(h.audio.effect_position(added).unwrap(), 0);
    assert!(h.commands.is_empty());
}
