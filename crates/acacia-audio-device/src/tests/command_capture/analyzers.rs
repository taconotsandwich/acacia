use crate::AudioMixer;
use crate::command_capture::AudioCommandCaptureLog;
use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedAudioCommand;
use acacia_audio_capture::RecordedAnalyzerDefinition;
use acacia_audio_capture::RecordedMixerCommand;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_capture_api::RecordedAnalyzerBlock;
use acacia_audio_capture_api::{RecordedAnalyzerEvent, RecordedAnalyzerObservation};
use acacia_audio_core::RenderLimits;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use super::*;
use acacia_audio_analysis::{
    AudioAnalyzer, AudioConstantQOptions, AudioConstantQSnapshot, AudioEnvelopeMode, AudioEnvelopeOptions,
    AudioLoudnessHistogram, AudioSpectrumOptions, AudioSpectrumSnapshot, AudioSpectrumWindow, EnvelopeAnalyzer,
    SpectrumAnalyzer,
};

fn block(observation: &mut RecordedAnalyzerObservation) -> &mut RecordedAnalyzerBlock {
    let RecordedAnalyzerEvent::Block(block) = &mut observation.event else {
        panic!()
    };
    block
}

pub(super) fn replay_finished(log: AudioCommandCaptureLog, expected: &[f32]) -> AudioCommandReplay {
    let serialized = serde_json::to_vec(&log).unwrap();
    let mut replay = AudioCommandReplay::new(
        serde_json::from_slice(&serialized).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut actual = Vec::new();
    while !replay.is_finished() {
        let mut output = vec![0.0; 674];
        let frames = replay.render(&mut output).unwrap();
        actual.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(actual, expected);
    replay
}

fn ids(log: &AudioCommandCaptureLog) -> Vec<u64> {
    log.commands
        .iter()
        .filter_map(|record| match &record.command {
            RecordedAudioCommand::Analyzer { command } => command.analyzer.as_ref().map(|analyzer| analyzer.id),
            _ => None,
        })
        .collect()
}

#[test]
fn command_capture_replays_analyzer_measurements_resets_pauses_and_retirement() {
    let mut run = Run::new();
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    mixer
        .start_envelope(
            AudioBusId::MASTER,
            &AudioEnvelopeOptions {
                hop_size: 17,
                mode: AudioEnvelopeMode::Rms,
                ..Default::default()
            },
        )
        .unwrap();
    mixer.start_loudness(AudioBusId::MASTER).unwrap();
    mixer
        .start_spectrum(
            AudioBusId::MASTER,
            &AudioSpectrumOptions {
                window_size: 128,
                hop_size: 31,
                min_hz: 100.0,
                max_hz: Some(12000.0),
                window: AudioSpectrumWindow::BlackmanHarris,
            },
        )
        .unwrap();
    mixer
        .start_constant_q(
            AudioBusId::MASTER,
            &AudioConstantQOptions {
                min_hz: 800.0,
                bands: 5,
                bands_per_octave: 3,
                hop_size: 47,
                window: AudioSpectrumWindow::Triangle,
            },
        )
        .unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(5171);
    mixer.reset_envelope(AudioBusId::MASTER).unwrap();
    mixer.reset_loudness(AudioBusId::MASTER).unwrap();
    run.render(29);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: true })
        .unwrap();
    mixer.reset_loudness(AudioBusId::MASTER).unwrap();
    mixer.reset_envelope(AudioBusId::MASTER).unwrap();
    run.render(193);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    for _ in 0..6 {
        run.render(4001);
    }
    let envelope = mixer.envelope(AudioBusId::MASTER).unwrap();
    let loudness = mixer.loudness(AudioBusId::MASTER).unwrap();
    assert!(loudness.momentary_lufs.is_finite());
    let histogram = mixer.loudness_histogram(AudioBusId::MASTER).unwrap();
    let spectrum = mixer.spectrum(AudioBusId::MASTER).unwrap();
    let constant_q = mixer.constant_q(AudioBusId::MASTER).unwrap();
    mixer.stop_envelope(AudioBusId::MASTER).unwrap();
    mixer.stop_loudness(AudioBusId::MASTER).unwrap();
    mixer.stop_spectrum(AudioBusId::MASTER).unwrap();
    mixer.stop_constant_q(AudioBusId::MASTER).unwrap();
    run.render(101);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_input_observations, 0);
    assert_eq!(
        log.analyzer_observations
            .iter()
            .filter(|observation| matches!(
                observation.event,
                RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock { reset: true, .. })
            ))
            .count(),
        4
    );
    let ids = ids(&log);
    let replay = replay_finished(log.clone(), &run.samples);
    assert_eq!(replay.envelope(ids[0]), Some(envelope));
    assert_eq!(replay.loudness(ids[1]), Some(loudness));
    let mut actual_histogram = AudioLoudnessHistogram::default();
    assert!(replay.read_loudness_histogram(ids[1], &mut actual_histogram));
    assert_eq!(actual_histogram, histogram);
    let mut actual_spectrum = AudioSpectrumSnapshot::default();
    assert!(replay.read_spectrum(ids[2], &mut actual_spectrum));
    assert_eq!(actual_spectrum, spectrum);
    let mut actual_q = AudioConstantQSnapshot::default();
    assert!(replay.read_constant_q(ids[3], &mut actual_q));
    assert_eq!(actual_q, constant_q);
    assert!(replay.envelope(ids[1]).is_none());
    assert!(!replay.read_spectrum(u64::MAX, &mut actual_spectrum));
    for fault in 0..6 {
        let mut malformed = log.clone();
        match fault {
            0 => block(&mut malformed.analyzer_observations[0]).channels = 0,
            1 => malformed.analyzer_observations[0].analyzer = u64::MAX,
            2 => block(&mut malformed.analyzer_observations[0]).samples = usize::MAX,
            3 => {
                let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command else {
                    panic!()
                };
                command.slot = usize::MAX;
            }
            4 => {
                let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command else {
                    panic!()
                };
                let RecordedAnalyzerDefinition::Envelope { options, .. } =
                    &mut command.analyzer.as_mut().unwrap().definition
                else {
                    panic!()
                };
                options.hop_size = 0;
            }
            5 => {
                block(
                    malformed
                        .analyzer_observations
                        .iter_mut()
                        .find(|value| value.analyzer == ids[2])
                        .unwrap(),
                )
                .reset = true
            }
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_replays_analyzers_embedded_in_graphs_and_transition_voices() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut graph = acacia_audio_mixer::mixer::graph::BusGraph::from_config(
        &config,
        &RenderLimits::new(64, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let analyzer = EnvelopeAnalyzer::new(
        &AudioEnvelopeOptions {
            hop_size: 13,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let bus_read = analyzer.shared();
    graph.buses[0].analyzers[4] = Some(Box::new(analyzer));
    run.audio.try_send(AudioCommand::SetBusGraph { graph }).unwrap();
    let old = transitions::old_voice(&mut run);
    run.render(33);
    let (mut transition, ready, _) = transitions::waiting(old, 81, true, AudioTransitionLatePolicy::WaitForReady);
    ready.store(true, std::sync::atomic::Ordering::Release);
    let analyzer = SpectrumAnalyzer::new(
        &AudioSpectrumOptions {
            window_size: 128,
            hop_size: 16,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let voice_read = analyzer.shared();
    transition.voices[0].as_mut().unwrap().pcm[2] = Some(Box::new(analyzer));
    run.audio.try_send(AudioCommand::TransitionGroup(transition)).unwrap();
    run.render(399);
    bus_read.request_reset();
    run.render(291);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let RecordedAudioCommand::Mixer { command } = &log.commands[0].command else {
        panic!()
    };
    let RecordedMixerCommand::SetBusGraph { graph } = command.as_ref() else {
        panic!()
    };
    let bus_id = graph.buses[0].analyzers[4].as_ref().unwrap().id;
    let RecordedAudioCommand::Transition { transition } = &log.commands[2].command else {
        panic!()
    };
    let voice_id = transition.voices[0].analyzers[2].as_ref().unwrap().id;
    let replay = replay_finished(log.clone(), &run.samples);
    assert_eq!(replay.envelope(bus_id), bus_read.read());
    let mut expected = AudioSpectrumSnapshot::default();
    assert!(voice_read.read_into(&mut expected));
    let mut actual = AudioSpectrumSnapshot::default();
    assert!(replay.read_spectrum(voice_id, &mut actual));
    assert_eq!(actual, expected);
    for count in [0, log.analyzer_observations.len() + 1] {
        let mut malformed = log.clone();
        if count == 0 {
            malformed.analyzer_observations.clear();
        } else {
            malformed
                .analyzer_observations
                .push(malformed.analyzer_observations.last().copied().unwrap());
        }
        let mut replay = AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(replay.render(&mut vec![0.0; run.samples.len() + 2]).is_err());
        assert!(replay.render(&mut [0.0; 2]).is_err());
    }
}

#[test]
fn command_capture_bounds_analyzer_observations_without_interrupting_analysis() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let analyzer = EnvelopeAnalyzer::new(
        &AudioEnvelopeOptions {
            hop_size: 11,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(1024);
    assert!(shared.read().unwrap().level > 0.01);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.status.input_bytes <= 256);
    assert!(log.status.missed_input_observations > 0);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_restores_prepared_analyzers_without_restarting_their_history() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let mut analyzer = EnvelopeAnalyzer::new(&AudioEnvelopeOptions::default(), 48000, None).unwrap();
    analyzer.analyze(&[1.0; 512], 2, 48000, 0);
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.render(517);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let id = ids(&log)[0];
    let replay = replay_finished(log, &run.samples);
    assert_eq!(replay.envelope(id), shared.read());
}

#[test]
fn command_capture_stopping_analyzer_capture_seals_reset_observations() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let analyzer = EnvelopeAnalyzer::new(&AudioEnvelopeOptions::default(), 48000, None).unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(511);
    capture.stop();
    let before = capture.snapshot();
    let expected = run.samples.clone();
    shared.request_reset();
    run.render(197);
    let after = capture.snapshot();
    assert_eq!(before.analyzer_observations, after.analyzer_observations);
    replay_finished(after, &expected);
}

#[test]
fn command_capture_replays_reset_requests_consumed_during_render() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let analyzer = EnvelopeAnalyzer::new(
        &AudioEnvelopeOptions {
            hop_size: 7,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(63);
    let running = AtomicBool::new(true);
    let started = std::sync::Barrier::new(2);
    shared.request_reset();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            started.wait();
            while running.load(Ordering::Acquire) {
                shared.request_reset();
                std::thread::yield_now();
            }
        });
        started.wait();
        for _ in 0..64 {
            run.render(127);
        }
        running.store(false, Ordering::Release);
    });
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.missed_input_observations, 0);
    assert!(log.analyzer_observations.iter().any(|value| matches!(
        value.event,
        RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock { reset: true, .. })
    )));
    let id = ids(&log)[0];
    let replay = replay_finished(log, &run.samples);
    assert_eq!(replay.envelope(id), shared.read());
}

#[test]
fn command_capture_command_budget_failure_detaches_analyzer_observations() {
    let mut run = Run::new();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_commands: 1,
            ..Default::default()
        })
        .unwrap();
    run.audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.7 })
        .unwrap();
    let analyzer = EnvelopeAnalyzer::new(&AudioEnvelopeOptions::default(), 48000, None).unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.render(997);
    assert!(shared.read().unwrap().level > 0.01);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 1);
    assert_eq!(log.status.input_bytes, 0);
    assert!(log.analyzer_observations.is_empty());
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}
