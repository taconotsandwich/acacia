use super::checkpoint::finish;
use super::*;
use crate::AudioMixer;
use crate::command_capture::AudioCommandReplay;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationInternal;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationState;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_audio_voice::voice::routing::VoiceSend;

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Room".into(),
                id: Some(9),
                effects: vec![AudioEffectConfig::Limiter {
                    ceiling_db: 0.0,
                    lookahead_ms: 0.25,
                    release_ms: 0.0,
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

#[test]
fn command_capture_checkpoint_preserves_live_compensation_lines_and_route_changes() {
    for warmup in [17, 129, 331] {
        let config = config();
        let mut run = Run::configured(config.clone());
        let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
        mixer.set_latency_compensation(73).unwrap();
        mixer
            .set_send(
                AudioBusId::from_raw(41),
                AudioBusId::from_raw(9),
                0.31,
                AudioSendTap::PostFader,
            )
            .unwrap();
        let voice_limiter = AudioEffectConfig::Limiter {
            ceiling_db: -6.0,
            lookahead_ms: 0.13,
            release_ms: 0.0,
        };
        let voice = run
            .audio
            .play(
                &clip(),
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: AudioPlayOptions {
                        bus: AudioBusId::from_raw(41),
                        looping: true,
                        ..Default::default()
                    },
                    preset: Some(AudioPreset {
                        effects: vec![voice_limiter.clone().into()],
                        sends: vec![VoiceSend {
                            bus: AudioBusId::from_raw(9),
                            level: 0.29,
                            tap: AudioSendTap::PreFader,
                        }],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        run.audio
            .play(
                &clip(),
                &AudioPlayOptions {
                    bus: AudioBusId::from_raw(9),
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(warmup);
        assert_eq!(mixer.latency_compensation().state, LatencyCompensationState::Active);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(117);
        run.audio.seek(voice, 0.003).unwrap();
        run.audio
            .apply_preset(
                voice,
                &AudioPreset {
                    effects: vec![voice_limiter.into()],
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(113);
        mixer
            .remove_send(
                AudioBusId::from_raw(41),
                AudioBusId::from_raw(9),
                AudioSendTap::PostFader,
            )
            .unwrap();
        mixer
            .set_send(
                AudioBusId::from_raw(41),
                AudioBusId::from_raw(9),
                0.41,
                AudioSendTap::PreFader,
            )
            .unwrap();
        run.render(29);
        run.audio.stop(voice, AudioFade::linear(0.0007)).unwrap();
        run.render(211);
        assert!(run.samples.iter().any(|value| value.abs() > 0.01));
        let log = finish(run, capture);
        assert!(log.checkpoint.as_ref().unwrap().compensation.is_some());
        for mutation in 0..3 {
            let mut invalid = log.clone();
            let bytes = invalid.checkpoint.as_mut().unwrap().compensation.as_mut().unwrap();
            match mutation {
                0 => bytes.clear(),
                1 => bytes[0] ^= 1,
                2 => bytes.push(0),
                _ => unreachable!(),
            }
            assert!(AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err());
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_inactive_compensation_states_and_recovery() {
    for state in [
        LatencyCompensationState::Pending,
        LatencyCompensationState::Disabled,
        LatencyCompensationState::BudgetExceeded,
        LatencyCompensationState::FormatMismatch,
    ] {
        let config = config();
        let mut run = Run::configured(config.clone());
        let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
        let format = if state == LatencyCompensationState::FormatMismatch {
            AudioSpeakerLayout::mono()
        } else {
            AudioSpeakerLayout::stereo()
        };
        let frames = if state == LatencyCompensationState::BudgetExceeded {
            2
        } else {
            73
        };
        let layout = acacia_audio_mixer::mixer::topology::GraphLayout::from_config(
            &config,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let compensation = acacia_audio_mixer::mixer::compensation::LatencyCompensation::new(
            frames,
            &format,
            64,
            48000,
            4,
            &layout,
            &run.audio.memory(),
        )
        .unwrap();
        let meter = std::sync::Arc::clone(&compensation.meter);
        run.audio
            .try_send(AudioCommand::SetLatencyCompensation {
                compensation: Some(compensation),
            })
            .unwrap();
        run.audio
            .play(
                &clip(),
                &AudioPlayOptions {
                    bus: AudioBusId::from_raw(41),
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(if state == LatencyCompensationState::Pending {
            0
        } else {
            37
        });
        if state == LatencyCompensationState::Disabled {
            let graph = acacia_audio_mixer::mixer::graph::BusGraph::from_config(
                &config,
                &RenderLimits::new(64, 2),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            run.audio.try_send(AudioCommand::SetBusGraph { graph }).unwrap();
            run.render(17);
        }
        assert_eq!(meter.read().state, state);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(113);
        mixer.set_latency_compensation(97).unwrap();
        run.render(317);
        mixer.set_latency_compensation(0).unwrap();
        run.render(113);
        finish(run, capture);
    }
}

#[test]
fn command_capture_checkpoint_omits_unused_compensation_memory() {
    let config = config();
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    mixer.set_latency_compensation(20000).unwrap();
    run.render(37);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 128 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(17);
    let log = finish(run, capture);
    assert!(log.checkpoint.unwrap().compensation.unwrap().len() < 1024);
}

#[test]
fn command_capture_checkpoint_rejects_oversized_delay_history_without_disturbing_playback() {
    let config = config();
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    mixer.set_latency_compensation(20000).unwrap();
    run.audio
        .try_send(AudioCommand::PlayOscillator {
            voice_id: AudioVoiceId::from_raw(41),
            oscillator: AudioOscillatorOptions::default(),
            start: VoiceStart::default(),
        })
        .unwrap();
    run.render(20117);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 65536,
            ..Default::default()
        })
        .unwrap();
    run.render(71);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::CapacityExceeded);
    assert_eq!(log.status.checkpoint_bytes, 65536);
    assert!(log.checkpoint.is_none());
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
    drop(capture);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(113);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
    finish(run, capture);
}
