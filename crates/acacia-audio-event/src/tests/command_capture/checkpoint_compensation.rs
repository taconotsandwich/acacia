use super::checkpoint::finish;
use super::*;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::SendTap;
use acacia_audio_core::RenderLimits;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationInternal;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationState;
use acacia_audio_mixer::mixer::topology::config::GraphLayoutInternal;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_voice::voice::oscillator::OscillatorOptions;
use acacia_audio_voice::voice::preset::AudioPreset;

fn config() -> AudioConfig {
    AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![
            BusConfig {
                name: "Dry".into(),
                id: Some(41),
                ..Default::default()
            },
            BusConfig {
                name: "Room".into(),
                id: Some(9),
                effects: vec![DspEffectConfig::Limiter {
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
            .set_send(BusId(41), BusId(9), 0.31, SendTap::PostFader)
            .unwrap();
        let voice = run
            .audio
            .play(
                &clip(),
                &PlayOptions {
                    bus: BusId(41),
                    looping: true,
                    preset: Some(AudioPreset {
                        effects: vec![
                            DspEffectConfig::Limiter {
                                ceiling_db: -6.0,
                                lookahead_ms: 0.13,
                                release_ms: 0.0,
                            }
                            .into(),
                        ],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        run.audio
            .set_send(voice, BusId(9), 0.29, SendTap::PreFader)
            .unwrap();
        run.audio
            .play(
                &clip(),
                &PlayOptions {
                    bus: BusId(9),
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(warmup);
        assert_eq!(
            mixer.latency_compensation().state,
            LatencyCompensationState::Active
        );
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(117);
        run.audio.seek(voice, 0.003).unwrap();
        run.audio
            .remove_send(voice, BusId(9), SendTap::PreFader)
            .unwrap();
        run.render(113);
        mixer
            .remove_send(BusId(41), BusId(9), SendTap::PostFader)
            .unwrap();
        mixer
            .set_send(BusId(41), BusId(9), 0.41, SendTap::PreFader)
            .unwrap();
        run.render(29);
        run.audio.stop(voice, Fade::linear(0.0007)).unwrap();
        run.render(211);
        assert!(run.samples.iter().any(|value| value.abs() > 0.01));
        let log = finish(run, capture);
        assert!(log.checkpoint.as_ref().unwrap().compensation.is_some());
        for mutation in 0..3 {
            let mut invalid = log.clone();
            let bytes = invalid
                .checkpoint
                .as_mut()
                .unwrap()
                .compensation
                .as_mut()
                .unwrap();
            match mutation {
                0 => bytes.clear(),
                1 => bytes[0] ^= 1,
                2 => bytes.push(0),
                _ => unreachable!(),
            }
            assert!(
                AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default())
                    .is_err()
            );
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
            SpeakerLayout::mono()
        } else {
            SpeakerLayout::stereo()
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
                &PlayOptions {
                    bus: BusId(41),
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
            run.audio
                .try_send(AudioCommand::SetBusGraph { graph })
                .unwrap();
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
            voice_id: VoiceId(41),
            oscillator: OscillatorOptions::default(),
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
    assert_eq!(
        log.status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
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
