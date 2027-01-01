use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioScheduledTime;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioMixerSettings, event::AudioTransitionLatePolicy,
    state::options::AudioPlayOptions,
};
use acacia_audio_mixer_control::control::AudioEffectLoadState;
use acacia_audio_voice::{voice::monitor::AudioVoiceMonitor, voice::preset::AudioPreset};
use acacia_loader::Handle;

fn fixture() -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        sample_rate: 1_000,
        buffer_size: 64,
        mix_layout: Some(AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, commands) = crossbeam_channel::bounded(1);
    (
        AudioState::new(sender, &config),
        MixerEngine::new_from_config(&config),
        commands,
    )
}

fn options(names: &[&str]) -> acacia_audio_mixer_control::preset::PresetPlayOptions {
    acacia_audio_mixer_control::preset::PresetPlayOptions {
        options: AudioPlayOptions {
            looping: true,
            marker_positions: vec![0.001],
            ..Default::default()
        },
        preset: Some(AudioPreset {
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
        }),
    }
}

fn impulse(gain: f32) -> Handle<AudioClip> {
    let handle = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([gain]), 1_000, 1, 1, 0.001),
    );
    handle
}

fn silence(engine: &mut MixerEngine, monitor: &AudioVoiceMonitor) {
    let mut output = [0.0; 64];
    engine.render(&mut output, 64, 1, 1_000);
    assert_eq!(output, [0.0; 64]);
    assert_eq!(monitor.position_seconds(), 0.0);
    assert_eq!(monitor.played_seconds(), 0.0);
    assert!(monitor.read_marker().is_none());
}

#[test]
fn initial_presets_hold_source_time_and_install_all_assets_before_rendering() {
    let (mut audio, mut engine, commands) = fixture();
    let voice = audio.play(&super::clip(), &options(&["first", "second"])).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    assert_eq!(audio.effect_count(voice).unwrap(), 0);
    silence(&mut engine, &monitor);
    assert_eq!(monitor.read().state, AudioRenderState::Scheduled);
    let first = impulse(0.25);
    let second = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&second);
    audio.update_impulse_responses(|name| Ok(if name == "first" { first.clone() } else { second.clone() }));
    assert!(commands.is_empty());
    silence(&mut engine, &monitor);
    acacia_loader::engine::handle_set_loaded(
        &second,
        AudioClip::buffered(std::sync::Arc::from([0.5]), 1_000, 1, 1, 0.001),
    );
    audio.update_impulse_responses(|_| panic!("resolved handles remain owned"));
    assert_eq!(audio.preset_load_state(voice), Some(&AudioEffectLoadState::Ready));
    let command = commands.recv().unwrap();
    let mut output = [0.0; 64];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
        engine.render(&mut output, 64, 1, 1_000);
    });
    assert_eq!(
        operations,
        acacia_benchmark_support::counting_alloc::MemoryOperations::default()
    );
    for _ in 0..16 {
        engine.render(&mut output, 64, 1, 1_000);
    }
    assert!(output.iter().all(|sample| (*sample - 0.125).abs() < 1e-5));
    assert!(monitor.played_seconds() > 0.0);
    assert!(monitor.read_marker().is_some());
}

#[test]
fn failed_initial_presets_remain_silent_and_retry_retirement_when_the_queue_is_full() {
    let (mut audio, mut engine, commands) = fixture();
    let voice = audio.play(&super::clip(), &options(&["missing"])).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    audio.update_impulse_responses(|_| Err(AudioError::Decode("missing impulse".into())));
    assert!(matches!(
        audio.preset_load_state(voice),
        Some(AudioEffectLoadState::Failed(_))
    ));
    audio.set_volume(voice, 0.5, AudioFade::IMMEDIATE).unwrap();
    audio.update_impulse_responses(|_| panic!("failed requests do not resolve again"));
    silence(&mut engine, &monitor);
    engine.apply_command(commands.recv().unwrap()).unwrap();
    audio.update_impulse_responses(|_| panic!("failed requests only await retirement"));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    assert!(commands.is_empty());
    assert!(monitor.read().state.is_terminal());
}

#[test]
fn stopping_a_pending_initial_preset_does_not_wait_for_its_fade_or_asset() {
    let (mut audio, mut engine, commands) = fixture();
    let voice = audio.play(&super::clip(), &options(&["later"])).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    audio
        .stop(
            voice,
            AudioFade {
                seconds: 1.0,
                shape: CurveShape::Linear,
            },
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    assert!(monitor.read().state.is_terminal());
    audio.update_impulse_responses(|_| panic!("stopped voices abandon pending assets"));
    assert!(commands.is_empty());
}

#[test]
fn scheduled_stop_retires_an_initial_preset_while_its_source_is_still_waiting() {
    let (mut audio, mut engine, commands) = fixture();
    let voice = audio.play(&super::clip(), &options(&["later"])).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    audio
        .stop_at(
            voice,
            AudioScheduledTime::DspSample(32),
            AudioFade {
                seconds: 1.0,
                shape: CurveShape::Linear,
            },
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    silence(&mut engine, &monitor);
    assert!(monitor.read().state.is_terminal());
    audio.update_impulse_responses(|_| panic!("stopped sources abandon their asset lookup"));
    assert!(commands.is_empty());
}

#[test]
fn failed_initial_presets_cancel_every_member_of_a_waiting_group() {
    let (mut audio, mut engine, commands) = fixture();
    let clip = super::clip();
    let (voices, gate) = audio
        .play_event_group(
            &[(&clip, options(&["missing"])), (&clip, options(&["later"]))],
            false,
            Default::default(),
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let waiting = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&waiting);
    audio.update_impulse_responses(|name| {
        if name == "missing" {
            Err(AudioError::Decode("missing impulse".into()))
        } else {
            Ok(waiting.clone())
        }
    });
    audio.update_impulse_responses(|_| panic!("requests retain resolved handles"));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let mut output = [0.0; 64];
    engine.render(&mut output, 64, 1, 1_000);
    assert_eq!(output, [0.0; 64]);
    assert!(gate.cancelled());
    for voice in voices {
        let monitor = audio.voice_monitor(voice).unwrap();
        assert!(monitor.read().state.is_terminal());
        assert_eq!(monitor.played_seconds(), 0.0);
    }
    audio.update_impulse_responses(|_| panic!("cancelled groups abandon pending assets"));
    assert!(commands.is_empty());
}

#[test]
fn grouped_layers_start_together_after_every_initial_preset_is_installed() {
    let (mut audio, mut engine, commands) = fixture();
    let clip = super::clip();
    let (voices, gate) = audio
        .play_event_group(
            &[(&clip, options(&["first"])), (&clip, options(&["second"]))],
            false,
            Default::default(),
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let first_monitor = audio.voice_monitor(voices[0]).unwrap();
    let second_monitor = audio.voice_monitor(voices[1]).unwrap();
    let first = impulse(0.25);
    let second = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&second);
    audio.update_impulse_responses(|name| Ok(if name == "first" { first.clone() } else { second.clone() }));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    silence(&mut engine, &first_monitor);
    assert_eq!(second_monitor.played_seconds(), 0.0);
    assert!(gate.sample().is_none());
    acacia_loader::engine::handle_set_loaded(
        &second,
        AudioClip::buffered(std::sync::Arc::from([0.5]), 1_000, 1, 1, 0.001),
    );
    audio.update_impulse_responses(|_| panic!("already resolved"));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let mut output = [0.0; 64];
    for _ in 0..16 {
        engine.render(&mut output, 64, 1, 1_000);
    }
    assert!(output.iter().all(|sample| (*sample - 0.75).abs() < 1e-5));
    assert_eq!(first_monitor.played_seconds(), second_monitor.played_seconds());
    assert!(first_monitor.played_seconds() > 0.0);
    assert!(gate.sample().is_some());
}

#[test]
fn transitions_keep_the_outgoing_audio_until_destination_presets_are_ready() {
    let (mut audio, mut engine, commands) = fixture();
    let clip = super::clip();
    let old = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let (voices, _) = audio
        .transition_event_group(
            &[old],
            &[(&clip, options(&["destination"]))],
            false,
            false,
            AudioFade {
                seconds: 0.064,
                shape: CurveShape::Linear,
            },
            Default::default(),
            AudioTransitionLatePolicy::WaitForReady,
            true,
            None,
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let monitor = audio.voice_monitor(voices[0]).unwrap();
    let mut output = [0.0; 64];
    for _ in 0..3 {
        engine.render(&mut output, 64, 1, 1_000);
        assert_eq!(output, [1.0; 64]);
        assert_eq!(monitor.played_seconds(), 0.0);
    }
    let room = impulse(0.25);
    audio.update_impulse_responses(|_| Ok(room.clone()));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    for _ in 0..32 {
        engine.render(&mut output, 64, 1, 1_000);
    }
    assert!(output.iter().all(|sample| (*sample - 0.25).abs() < 1e-5));
    assert!(audio.voice_monitor(old).unwrap().read().state.is_terminal());
    assert!(monitor.played_seconds() > 0.0);
}

#[test]
fn completing_an_initial_preset_preserves_an_explicit_pause() {
    let (mut audio, mut engine, commands) = fixture();
    let voice = audio.play(&super::clip(), &options(&["room"])).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    audio.pause(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let room = impulse(0.25);
    audio.update_impulse_responses(|_| Ok(room.clone()));
    engine.apply_command(commands.recv().unwrap()).unwrap();
    silence(&mut engine, &monitor);
    assert_eq!(monitor.read().state, AudioRenderState::Paused);
    audio.resume(voice).unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let mut output = [0.0; 64];
    for _ in 0..16 {
        engine.render(&mut output, 64, 1, 1_000);
    }
    assert!(output.iter().all(|sample| (*sample - 0.25).abs() < 1e-5));
}

#[test]
fn invalid_initial_impulse_references_restore_the_previous_voice_allocation() {
    let config = AudioMixerSettings {
        sample_rate: 1_000,
        buffer_size: 64,
        virtual_voices: 1,
        mix_layout: Some(AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, commands) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let old = audio
        .play(
            &super::clip(),
            &AudioPlayOptions {
                looping: true,
                priority: acacia_audio_core::AudioPriority::new(1),
                ..Default::default()
            },
        )
        .unwrap();
    engine.apply_command(commands.recv().unwrap()).unwrap();
    let mut invalid = options(&[""]);
    invalid.options.priority = acacia_audio_core::AudioPriority::new(200);
    assert!(audio.play(&super::clip(), &invalid).is_err());
    assert_eq!(audio.voice_pool.virtual_count(), 1);
    assert!(commands.is_empty());
    let mut output = [0.0; 64];
    engine.render(&mut output, 64, 1, 1_000);
    assert_eq!(output, [1.0; 64]);
    assert!(!audio.voice_monitor(old).unwrap().read().state.is_terminal());
}
