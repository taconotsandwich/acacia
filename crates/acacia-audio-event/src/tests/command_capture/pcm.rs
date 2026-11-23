use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::input::timestamp::AudioPcmRead;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::{
    pcm::AudioPcmFormat, pcm::AudioPcmOptions, pcm::AudioPcmStatus, pcm::AudioPcmSubscription,
};

use super::*;

type Packet = (AudioPcmRead, Vec<f32>);

fn drain(mut read: impl FnMut(&mut [f32]) -> Result<AudioPcmRead, AudioError>) -> Vec<Packet> {
    let mut packets = Vec::new();
    loop {
        let mut output = [0.0; 6];
        let stamp = read(&mut output).unwrap();
        if stamp.frames == 0 {
            break;
        }
        packets.push((stamp, output[..stamp.frames * 2].to_vec()));
    }
    packets
}

fn finished(
    log: AudioCommandCaptureLog,
    expected: &[f32],
    chunk: usize,
) -> (AudioCommandReplay, Vec<u64>) {
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_input_observations, 0);
    let ids = log
        .checkpoint
        .as_ref()
        .unwrap()
        .analyzers()
        .map(|analyzer| analyzer.id)
        .chain(
            log.commands
                .iter()
                .filter_map(|record| match &record.command {
                    RecordedAudioCommand::Analyzer { command } => {
                        command.analyzer.as_ref().map(|analyzer| analyzer.id)
                    }
                    _ => None,
                }),
        )
        .collect();
    let serialized = serde_json::to_vec(&log).unwrap();
    let mut replay = AudioCommandReplay::new(
        serde_json::from_slice(&serialized).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut actual = Vec::new();
    while !replay.is_finished() {
        let mut output = vec![0.0; chunk * 2];
        let frames = replay.render(&mut output).unwrap();
        actual.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(actual, expected);
    (replay, ids)
}

fn voice(run: &mut Run, capacity: u32) -> (VoiceId, AudioPcmSubscription) {
    let voice = run
        .audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let reader = run
        .audio
        .subscribe_pcm(
            voice,
            AudioPcmOptions {
                capacity_frames: capacity,
            },
        )
        .unwrap();
    (voice, reader)
}

#[test]
fn command_capture_replays_voice_and_bus_pcm_pressure_timestamps_and_retirement() {
    let mut run = Run::new();
    let config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (voice, mut voice_pcm) = voice(&mut run, 11);
    let mut bus_pcm = mixer
        .subscribe_pcm(
            BusId(0),
            AudioPcmOptions {
                capacity_frames: 19,
            },
        )
        .unwrap();
    let mut expected = [Vec::new(), Vec::new()];
    for frames in [37, 9, 23, 131] {
        run.render(frames);
        if frames != 37 {
            expected[0].extend(drain(|out| voice_pcm.read(out)));
            expected[1].extend(drain(|out| bus_pcm.read(out)));
        }
    }
    run.audio.set_paused(true).unwrap();
    run.render(13);
    run.audio.set_paused(false).unwrap();
    run.audio
        .try_send(AudioCommand::SeekVoice {
            voice_id: voice,
            frame: 100,
        })
        .unwrap();
    run.render(17);
    expected[0].extend(drain(|out| voice_pcm.read(out)));
    expected[1].extend(drain(|out| bus_pcm.read(out)));
    voice_pcm.stop();
    bus_pcm.stop();
    run.render(37);
    run.audio.reap_pcm();
    mixer.reap_pcm();
    run.render(11);
    let status = [voice_pcm.status(), bus_pcm.status()];
    assert!(
        status
            .iter()
            .all(|status| status.finished && status.dropped_frames > 0)
    );
    assert!(expected.iter().all(|packets| {
        packets
            .iter()
            .any(|(stamp, _)| stamp.discontinuous && stamp.dropped_frames > 0)
    }));
    capture.stop();
    let log = capture.snapshot();
    for chunk in [1, 19, 257] {
        let (mut replay, ids) = finished(log.clone(), &run.samples, chunk);
        assert_eq!(ids.len(), 2);
        for index in 0..2 {
            let id = ids[index];
            assert_eq!(replay.pcm_format(id), Some(voice_pcm.format()));
            assert!(replay.read_pcm(id, &mut [0.0; 3]).is_err());
            assert_eq!(drain(|out| replay.read_pcm(id, out)), expected[index]);
            assert_eq!(replay.pcm_status(id), Some(status[index]));
        }
        assert!(replay.read_pcm(u64::MAX, &mut []).is_err());
        assert!(replay.pcm_status(u64::MAX).is_none());
    }
}

#[test]
fn command_capture_replays_pcm_admission_with_concurrent_native_reads() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (_, mut reader) = voice(&mut run, 17);
    let done = Arc::new(AtomicBool::new(false));
    let consumer_done = done.clone();
    let consumer = std::thread::spawn(move || {
        let mut expected = Vec::new();
        while !consumer_done.load(Ordering::Acquire) {
            expected.extend(drain(|out| reader.read(out)));
            std::thread::yield_now();
        }
        expected.extend(drain(|out| reader.read(out)));
        (expected, reader)
    });
    for _ in 0..64 {
        run.render(197);
    }
    done.store(true, Ordering::Release);
    let (expected, reader) = consumer.join().unwrap();
    reader.stop();
    run.render(17);
    let status = reader.status();
    capture.stop();
    let log = capture.snapshot();
    let (mut replay, ids) = finished(log, &run.samples, 97);
    assert_eq!(drain(|out| replay.read_pcm(ids[0], out)), expected);
    assert_eq!(replay.pcm_status(ids[0]), Some(status));
}

#[test]
fn command_capture_rejects_invalid_pcm_recipes_and_incomplete_decisions() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (_, _reader) = voice(&mut run, 17);
    run.render(37);
    capture.stop();
    let log = capture.snapshot();
    let write = log
        .analyzer_observations
        .iter()
        .position(|observation| matches!(observation.event, RecordedAnalyzerEvent::PcmWrite { .. }))
        .unwrap();
    for fault in 0..4 {
        let mut malformed = log.clone();
        if fault < 2 {
            let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[1].command
            else {
                panic!()
            };
            let RecordedAnalyzerDefinition::Pcm { format, options } =
                &mut command.analyzer.as_mut().unwrap().definition
            else {
                panic!()
            };
            if fault == 0 {
                format.channels = 0;
            } else {
                options.capacity_frames = 0;
            }
        } else {
            let RecordedAnalyzerEvent::PcmWrite { frames, accepted } =
                &mut malformed.analyzer_observations[write].event
            else {
                panic!()
            };
            if fault == 2 {
                *accepted = *frames + 1;
            } else {
                *frames = usize::MAX;
            }
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
    for fault in 0..4 {
        let mut malformed = log.clone();
        match fault {
            0 => {
                malformed.analyzer_observations.remove(write);
            }
            1 => {
                malformed
                    .analyzer_observations
                    .push(malformed.analyzer_observations[write]);
            }
            2 => {
                let RecordedAnalyzerEvent::PcmWrite { frames, .. } =
                    &mut malformed.analyzer_observations[write].event
                else {
                    panic!()
                };
                *frames += 1;
            }
            3 => {
                malformed.analyzer_observations[write - 1].event =
                    RecordedAnalyzerEvent::PcmState {
                        closed: true,
                        finished: false,
                    };
            }
            _ => unreachable!(),
        }
        let mut replay =
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(replay.render(&mut [0.0; 128]).is_err(), "fault {fault}");
        assert!(replay.render(&mut [0.0; 2]).is_err());
    }
}

#[test]
fn command_capture_pcm_budget_exhaustion_does_not_change_native_output() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let (_, mut reader) = voice(&mut run, 17);
    run.render(37);
    let first = drain(|out| reader.read(out));
    run.render(37);
    let second = drain(|out| reader.read(out));
    assert_eq!(
        first.iter().map(|(stamp, _)| stamp.frames).sum::<usize>(),
        17
    );
    assert_eq!(
        second.iter().map(|(stamp, _)| stamp.frames).sum::<usize>(),
        17
    );
    assert_eq!(reader.status().dropped_frames, 40);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.status.missed_input_observations > 0);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_replays_pcm_readers_closed_before_writing_or_by_format_changes() {
    for format_change in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let format = AudioPcmFormat {
            sample_rate: if format_change { 44100 } else { 48000 },
            channels: 2,
        };
        let (tap, reader) = acacia_audio_mixer::pcm::subscribe(
            format,
            run.audio.clock_handle(),
            AudioPcmOptions {
                capacity_frames: 17,
            },
            None,
        )
        .unwrap();
        run.audio
            .try_send(AudioCommand::SetBusAnalyzer {
                bus: BusId(0),
                slot: 3,
                analyzer: Some(Box::new(tap)),
            })
            .unwrap();
        run.audio.play(&clip(), &PlayOptions::default()).unwrap();
        if !format_change {
            reader.stop();
        }
        run.render(71);
        assert!(reader.status().finished);
        assert_eq!(reader.status().available_frames, 0);
        capture.stop();
        let log = capture.snapshot();
        let (mut replay, ids) = finished(log.clone(), &run.samples, 7);
        assert_eq!(replay.pcm_format(ids[0]), Some(format));
        assert_eq!(replay.pcm_status(ids[0]), Some(reader.status()));
        assert!(drain(|out| replay.read_pcm(ids[0], out)).is_empty());
        if !format_change {
            let mut malformed = log;
            let last = malformed
                .analyzer_observations
                .iter_mut()
                .rev()
                .find(|observation| {
                    matches!(observation.event, RecordedAnalyzerEvent::PcmState { .. })
                })
                .unwrap();
            last.event = RecordedAnalyzerEvent::PcmState {
                closed: false,
                finished: true,
            };
            let mut replay =
                AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            assert!(replay.render(&mut [0.0; 256]).is_err());
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_pcm_gaps_counters_and_closed_readers() {
    for closed in [false, true] {
        let mut run = Run::new();
        let config = AudioConfig {
            buffer_size: 64,
            physical_voices: 4,
            virtual_voices: 4,
            ..Default::default()
        };
        let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
        let (_, mut voice) = voice(&mut run, 11);
        let mut bus = mixer
            .subscribe_pcm(
                BusId(0),
                AudioPcmOptions {
                    capacity_frames: 19,
                },
            )
            .unwrap();
        run.render(37);
        assert_eq!(
            drain(|out| voice.read(out))
                .iter()
                .map(|(stamp, _)| stamp.frames)
                .sum::<usize>(),
            11
        );
        assert_eq!(
            drain(|out| bus.read(out))
                .iter()
                .map(|(stamp, _)| stamp.frames)
                .sum::<usize>(),
            19
        );
        if closed {
            voice.stop();
            bus.stop();
        }
        let before = [bus.status(), voice.status()];
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        let mut expected = [Vec::new(), Vec::new()];
        for frames in [17, 71, 23] {
            run.render(frames);
            expected[0].extend(drain(|out| bus.read(out)));
            expected[1].extend(drain(|out| voice.read(out)));
        }
        let after = [bus.status(), voice.status()];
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
        let initial =
            AudioCommandReplay::new(log.clone(), &acacia_audio_core::AudioMemory::default())
                .unwrap();
        for index in 0..2 {
            assert_eq!(initial.pcm_status(ids[index]), Some(before[index]));
        }
        if !closed {
            assert_eq!(expected[0][0].0.dropped_frames, 18);
            assert_eq!(expected[1][0].0.dropped_frames, 26);
            assert_eq!(expected[0][0].0.source_frame, 37);
            assert_eq!(expected[1][0].0.source_frame, 37);
        }
        for chunk in [1, 131] {
            let (mut replay, ids) = finished(log.clone(), &run.samples, chunk);
            for index in 0..2 {
                assert_eq!(
                    drain(|out| replay.read_pcm(ids[index], out)),
                    expected[index]
                );
                assert_eq!(replay.pcm_status(ids[index]), Some(after[index]));
            }
        }
        for fault in 0..4 {
            let mut broken = log.clone();
            {
                let mut saved = broken.checkpoint.as_mut().unwrap().analyzers_mut();
                let analyzer = saved.next().unwrap();
                match fault {
                    0 => analyzer.history = None,
                    1 => analyzer.history.as_mut().unwrap().clear(),
                    2 => {
                        analyzer.history.as_mut().unwrap().pop();
                    }
                    _ => analyzer.history.as_mut().unwrap().push(0),
                }
            }
            assert!(
                AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
                    .is_err()
            );
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_pcm_queue_pressure_across_captures() {
    let mut run = Run::new();
    let (_, mut reader) = voice(&mut run, 17);
    run.render(37);
    for _ in 0..3 {
        // Keep old PCM queued at the capture boundary; a new interval must not
        // replay those frames or make room for writes the original dropped.
        assert_eq!(reader.status().available_frames, 17);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(13);
        let prior = drain(|out| reader.read(out));
        assert_eq!(
            prior.iter().map(|(stamp, _)| stamp.frames).sum::<usize>(),
            17
        );
        let mut expected = Vec::new();
        run.render(29);
        expected.extend(drain(|out| reader.read(out)));
        run.render(37);
        let after = reader.status();
        capture.stop();
        let log = capture.snapshot();
        drop(capture);
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert!(matches!(
            log.analyzer_observations
                .iter()
                .find(|o| matches!(o.event, RecordedAnalyzerEvent::PcmWrite { .. }))
                .unwrap()
                .event,
            RecordedAnalyzerEvent::PcmWrite { accepted: 0, .. }
        ));
        let (mut replay, ids) = finished(log, &run.samples, 11);
        let packets = drain(|out| replay.read_pcm(ids[0], out));
        assert_eq!(&packets[..expected.len()], expected.as_slice());
        assert_eq!(
            packets[expected.len()..]
                .iter()
                .map(|(stamp, _)| stamp.frames)
                .sum::<usize>(),
            17
        );
        assert_eq!(
            replay.pcm_status(ids[0]),
            Some(AudioPcmStatus {
                available_frames: 0,
                ..after
            })
        );
    }
}

#[test]
fn command_capture_checkpoint_keeps_pcm_timestamps_while_the_consumer_reads() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let (_, mut reader) = voice(&mut run, 17);
    run.render(37);
    drain(|out| reader.read(out));
    let done = AtomicBool::new(false);
    let ready = std::sync::Barrier::new(2);
    let (capture, expected) = std::thread::scope(|scope| {
        let consumer = scope.spawn(|| {
            let mut expected = Vec::new();
            ready.wait();
            while !done.load(Ordering::Acquire) {
                expected.extend(drain(|out| reader.read(out)));
                std::thread::yield_now();
            }
            expected.extend(drain(|out| reader.read(out)));
            expected
        });
        ready.wait();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        for _ in 0..64 {
            run.render(197);
        }
        done.store(true, Ordering::Release);
        (capture, consumer.join().unwrap())
    });
    reader.stop();
    run.render(17);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    let (mut replay, ids) = finished(log, &run.samples, 31);
    assert_eq!(drain(|out| replay.read_pcm(ids[0], out)), expected);
    assert_eq!(replay.pcm_status(ids[0]), Some(reader.status()));
}
