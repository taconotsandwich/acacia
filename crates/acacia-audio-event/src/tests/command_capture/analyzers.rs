use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedAnalyzerBlock;
use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
use acacia_audio_mixer::command_capture::RecordedAnalyzerObservation;
use acacia_audio_mixer::command_capture::RecordedMixerCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::mixer::RenderLimits;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::{
    analysis::ConstantQOptions, analysis::ConstantQSnapshot, analysis::EnvelopeMode,
    analysis::EnvelopeOptions, analysis::LoudnessHistogram, analysis::SpectrumOptions,
    analysis::SpectrumSnapshot, analysis::SpectrumWindow, analysis::envelope::EnvelopeAnalyzer,
    analysis::spectrum::SpectrumAnalyzer,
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
            RecordedAudioCommand::Analyzer { command } => {
                command.analyzer.as_ref().map(|analyzer| analyzer.id)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn command_capture_replays_analyzer_measurements_resets_pauses_and_retirement() {
    let mut run = Run::new();
    let config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    mixer
        .start_envelope(
            BusId(0),
            &EnvelopeOptions {
                hop_size: 17,
                mode: EnvelopeMode::Rms,
                ..Default::default()
            },
        )
        .unwrap();
    mixer.start_loudness(BusId(0)).unwrap();
    mixer
        .start_spectrum(
            BusId(0),
            &SpectrumOptions {
                window_size: 128,
                hop_size: 31,
                min_hz: 100.0,
                max_hz: Some(12000.0),
                window: SpectrumWindow::BlackmanHarris,
            },
        )
        .unwrap();
    mixer
        .start_constant_q(
            BusId(0),
            &ConstantQOptions {
                min_hz: 800.0,
                bands: 5,
                bands_per_octave: 3,
                hop_size: 47,
                window: SpectrumWindow::Triangle,
            },
        )
        .unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(5171);
    mixer.reset_envelope(BusId(0)).unwrap();
    mixer.reset_loudness(BusId(0)).unwrap();
    run.render(29);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: true })
        .unwrap();
    mixer.reset_loudness(BusId(0)).unwrap();
    mixer.reset_envelope(BusId(0)).unwrap();
    run.render(193);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    for _ in 0..6 {
        run.render(4001);
    }
    let envelope = mixer.envelope(BusId(0)).unwrap();
    let loudness = mixer.loudness(BusId(0)).unwrap();
    assert!(loudness.momentary_lufs.is_finite());
    let histogram = mixer.loudness_histogram(BusId(0)).unwrap();
    let spectrum = mixer.spectrum(BusId(0)).unwrap();
    let constant_q = mixer.constant_q(BusId(0)).unwrap();
    mixer.stop_envelope(BusId(0)).unwrap();
    mixer.stop_loudness(BusId(0)).unwrap();
    mixer.stop_spectrum(BusId(0)).unwrap();
    mixer.stop_constant_q(BusId(0)).unwrap();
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
    let mut actual_histogram = LoudnessHistogram::default();
    assert!(replay.read_loudness_histogram(ids[1], &mut actual_histogram));
    assert_eq!(actual_histogram, histogram);
    let mut actual_spectrum = SpectrumSnapshot::default();
    assert!(replay.read_spectrum(ids[2], &mut actual_spectrum));
    assert_eq!(actual_spectrum, spectrum);
    let mut actual_q = ConstantQSnapshot::default();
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
                let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command
                else {
                    panic!()
                };
                command.slot = usize::MAX;
            }
            4 => {
                let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command
                else {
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
    let config = AudioConfig {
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
        &EnvelopeOptions {
            hop_size: 13,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let bus_read = analyzer.shared();
    graph.buses[0].analyzers[4] = Some(Box::new(analyzer));
    run.audio
        .try_send(AudioCommand::SetBusGraph { graph })
        .unwrap();
    let old = transitions::old_voice(&mut run);
    run.render(33);
    let (mut transition, ready, _) =
        transitions::waiting(old, 81, true, TransitionLatePolicy::WaitForReady);
    ready.store(true, std::sync::atomic::Ordering::Release);
    let analyzer = SpectrumAnalyzer::new(
        &SpectrumOptions {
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
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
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
    let mut expected = SpectrumSnapshot::default();
    assert!(voice_read.read_into(&mut expected));
    let mut actual = SpectrumSnapshot::default();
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
        let mut replay =
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(
            replay
                .render(&mut vec![0.0; run.samples.len() + 2])
                .is_err()
        );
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
        &EnvelopeOptions {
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
            bus: BusId(0),
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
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
    let mut analyzer = EnvelopeAnalyzer::new(&EnvelopeOptions::default(), 48000, None).unwrap();
    analyzer.analyze(&[1.0; 512], 2, 48000, 0);
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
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
    let analyzer = EnvelopeAnalyzer::new(&EnvelopeOptions::default(), 48000, None).unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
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
        &EnvelopeOptions {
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
            bus: BusId(0),
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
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
            &PlayOptions {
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
    let analyzer = EnvelopeAnalyzer::new(&EnvelopeOptions::default(), 48000, None).unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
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
