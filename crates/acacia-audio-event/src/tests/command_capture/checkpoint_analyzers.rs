use super::*;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::{
    analysis::ConstantQOptions, analysis::ConstantQSnapshot, analysis::EnvelopeMode,
    analysis::EnvelopeOptions, analysis::EnvelopeSnapshot, analysis::LoudnessHistogram,
    analysis::LoudnessSnapshot, analysis::SpectrumOptions, analysis::SpectrumSnapshot,
    analysis::SpectrumWindow, analysis::envelope::EnvelopeAnalyzer,
    analysis::spectrum::SpectrumAnalyzer,
};

struct Measurements {
    envelope: Option<EnvelopeSnapshot>,
    loudness: Option<LoudnessSnapshot>,
    histogram: Option<LoudnessHistogram>,
    spectrum: Option<SpectrumSnapshot>,
    constant_q: Option<ConstantQSnapshot>,
}

impl Measurements {
    fn read(mixer: &AudioMixer) -> Self {
        Self {
            envelope: mixer.envelope(BusId(0)),
            loudness: mixer.loudness(BusId(0)),
            histogram: mixer.loudness_histogram(BusId(0)),
            spectrum: mixer.spectrum(BusId(0)),
            constant_q: mixer.constant_q(BusId(0)),
        }
    }

    fn assert_replay(&self, replay: &AudioCommandReplay, ids: &[u64]) {
        // The mixer slots are spectrum, loudness, constant-Q, then envelope.
        let mut spectrum = SpectrumSnapshot::default();
        let spectrum = replay
            .read_spectrum(ids[0], &mut spectrum)
            .then_some(spectrum);
        assert_eq!(spectrum, self.spectrum);
        assert_eq!(replay.loudness(ids[1]), self.loudness);
        assert_eq!(replay.envelope(ids[3]), self.envelope);
        let mut histogram = LoudnessHistogram::default();
        let histogram = replay
            .read_loudness_histogram(ids[1], &mut histogram)
            .then_some(histogram);
        assert_eq!(histogram, self.histogram);
        let mut constant_q = ConstantQSnapshot::default();
        let constant_q = replay
            .read_constant_q(ids[2], &mut constant_q)
            .then_some(constant_q);
        assert_eq!(constant_q, self.constant_q);
    }
}

fn install(run: &Run) -> AudioMixer {
    let config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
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
                window: SpectrumWindow::BlackmanHarris,
                ..Default::default()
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
    mixer
}

#[test]
fn command_capture_checkpoint_restores_analyzer_publications_histories_and_pending_resets() {
    let mut run = Run::new();
    let prior = run.audio.capture_commands(Default::default()).unwrap();
    let mixer = install(&run);
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(150071);
    prior.stop();
    drop(prior);
    for round in 0..3 {
        if round == 1 {
            run.audio.set_paused(true).unwrap();
            run.render(7);
            mixer.reset_envelope(BusId(0)).unwrap();
            mixer.reset_loudness(BusId(0)).unwrap();
        }
        let before = Measurements::read(&mixer);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(41);
        run.audio.set_paused(false).unwrap();
        run.render(7193);
        mixer.reset_envelope(BusId(0)).unwrap();
        mixer.reset_loudness(BusId(0)).unwrap();
        run.render(17);
        run.render(24073);
        let after = Measurements::read(&mixer);
        capture.stop();
        let log = capture.snapshot();
        drop(capture);
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(log.status.missed_input_observations, 0);
        let ids: Vec<_> = log
            .checkpoint
            .as_ref()
            .unwrap()
            .analyzers()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids.len(), 4);
        let replay =
            AudioCommandReplay::new(log.clone(), &acacia_audio_core::AudioMemory::default())
                .unwrap();
        before.assert_replay(&replay, &ids);
        drop(replay);
        let replay = analyzers::replay_finished(log.clone(), &run.samples);
        after.assert_replay(&replay, &ids);
        assert_eq!(super::replay(log, &[1, 17, 2048]), run.samples);
    }
}

#[test]
fn command_capture_checkpoint_requires_valid_analyzer_history_and_unique_identities() {
    let mut run = Run::new();
    let _mixer = install(&run);
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(137);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(97);
    let log = checkpoint::finish(run, capture);
    for fault in 0..7 {
        let mut invalid = log.clone();
        {
            let mut analyzers = invalid.checkpoint.as_mut().unwrap().analyzers_mut();
            let first = analyzers.next().unwrap();
            match fault {
                0 => first.history = None,
                1 => first.history.as_mut().unwrap().clear(),
                2 => {
                    first.history.as_mut().unwrap().pop();
                }
                3 => first.history.as_mut().unwrap().push(0),
                4 => first.history = analyzers.next().unwrap().history.clone(),
                5 => first.id = 0,
                6 => first.id = analyzers.next().unwrap().id,
                _ => unreachable!(),
            }
        }
        assert!(
            AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_checkpoint_accounts_for_analyzer_history_before_writing() {
    let mut run = Run::new();
    let mut analyzer = SpectrumAnalyzer::new(
        &SpectrumOptions {
            window_size: 4096,
            hop_size: 1,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    analyzer.analyze(&[0.25; 74], 2, 48000, 0);
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    run.render(1);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 4096,
            ..Default::default()
        })
        .unwrap();
    run.render(3);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(
        log.status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
    assert_eq!(log.status.checkpoint_bytes, 4096);
    assert!(log.checkpoint.is_none());
    let mut reading = SpectrumSnapshot::default();
    assert!(shared.read_into(&mut reading));
    assert!(reading.sequence > 0);
}

#[test]
fn command_capture_checkpoint_keeps_analyzers_on_active_scheduled_and_pending_voices() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let scheduled = run
        .audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                start_at: Some(301.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let (mut transition, ready, _) =
        transitions::waiting(old, 193, true, TransitionLatePolicy::WaitForReady);
    let options = EnvelopeOptions {
        hop_size: 13,
        ..Default::default()
    };
    let mut prepared = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    prepared.analyze(&[0.33; 37], 1, 48000, 0);
    let pending_read = prepared.shared();
    transition.voices[0].as_mut().unwrap().pcm[3] = Some(Box::new(prepared));
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    let mut readers = Vec::new();
    for id in [old, scheduled] {
        let analyzer = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
        readers.push(analyzer.shared());
        run.audio
            .try_send(AudioCommand::SetVoiceAnalyzer {
                voice_id: id,
                slot: 5,
                analyzer: Some(Box::new(analyzer)),
            })
            .unwrap();
    }
    readers.push(pending_read);
    run.render(117);
    let before: Vec<_> = readers.iter().map(|reader| reader.read()).collect();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    ready.store(true, std::sync::atomic::Ordering::Release);
    run.render(137);
    run.render(173);
    let log = checkpoint::finish(run, capture);
    let saved = log.checkpoint.as_ref().unwrap();
    assert_eq!(saved.active.iter().flatten().count(), 1);
    assert_eq!(saved.scheduled.iter().flatten().count(), 1);
    assert_eq!(saved.transitions.iter().flatten().count(), 1);
    let ids: Vec<_> = saved.analyzers().map(|analyzer| analyzer.id).collect();
    assert_eq!(ids.len(), 3);
    let mut replay =
        AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).unwrap();
    for (id, expected) in ids.iter().zip(before) {
        assert_eq!(replay.envelope(*id), expected);
    }
    while !replay.is_finished() {
        replay.render(&mut [0.0; 22]).unwrap();
    }
    for (id, reader) in ids.iter().zip(readers) {
        assert_eq!(replay.envelope(*id), reader.read());
    }
}

#[test]
fn command_capture_checkpoint_retains_fresh_analyzers_without_rendering() {
    let mut run = Run::new();
    let mixer = install(&run);
    run.render(0);
    let before = Measurements::read(&mixer);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    let ids: Vec<_> = log
        .checkpoint
        .as_ref()
        .unwrap()
        .analyzers()
        .map(|a| a.id)
        .collect();
    let replay = AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.is_finished());
    before.assert_replay(&replay, &ids);
}
