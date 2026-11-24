use super::*;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_clock::clock::deadline::RecordedScheduledTime;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::command_capture::RecordedTimedCommand;
use acacia_audio_mixer::state::options::PlayOptions;

#[test]
fn midi_capture_preserves_message_bytes_and_shared_musical_deadline_retiming() {
    let run = Run::new();
    let mut beats = BeatClock::new(run.audio.clock_handle());
    let at = beats.schedule_beat(&run.audio, 1.0).unwrap();
    let mut schedule = acacia_audio_clock::clock::deadline::ReplaySchedule::new(
        run.audio.clock_handle(),
        &acacia_audio_core::AudioMemory::default(),
    );
    let mut recorded = Vec::new();
    for bytes in [&[0x90, 60, 127][..], &[0xf0, 0x7f, 127, 4, 1, 0, 64, 0xf7]] {
        let command = AudioCommand::SendMidi {
            voice_id: VoiceId(3),
            packet: acacia_audio_mixer::midi::sampler::queue::Packet::new(
                acacia_audio_mixer::midi::message::MidiMessage::new(bytes).unwrap(),
                at.clone(),
                &run.audio.memory(),
            )
            .unwrap(),
        };
        let (encoded, _) = acacia_audio_mixer::command_capture::commands::encode(
            &command,
            4096,
            &run.audio.memory(),
        )
        .unwrap();
        let acacia_audio_mixer::command_capture::RecordedAudioCommand::Timed { command } =
            encoded.decode()
        else {
            panic!("timed MIDI command")
        };
        let AudioCommand::SendMidi { voice_id, packet } =
            command.prepare(&mut schedule, &run.audio.memory()).unwrap()
        else {
            panic!("MIDI command")
        };
        assert_eq!(voice_id, VoiceId(3));
        assert_eq!(packet.message.as_bytes(), bytes);
        assert_eq!(packet.at.dsp_sample(), 24000);
        recorded.push(packet.at);
    }
    beats.set_bpm(60.0).unwrap();
    let update = run.rx.recv().unwrap();
    let (encoded, _) =
        acacia_audio_mixer::command_capture::commands::encode(&update, 4096, &run.audio.memory())
            .unwrap();
    let acacia_audio_mixer::command_capture::RecordedAudioCommand::Timed { command } =
        encoded.decode()
    else {
        panic!("timed update")
    };
    let AudioCommand::UpdateMusicalDeadlines(update) =
        command.prepare(&mut schedule, &run.audio.memory()).unwrap()
    else {
        panic!("deadline update")
    };
    let memory =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| update.apply());
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(recorded.iter().all(|at| at.dsp_sample() == 48000));
    for invalid in ["[]", "[144,60]", "[144,128,1]", "[240,1,2]"] {
        assert!(
            serde_json::from_str::<acacia_audio_mixer::midi::message::MidiMessage>(invalid)
                .is_err()
        );
    }
}

fn play_at(run: &mut Run, at: ScheduledTime, volume: f32) -> VoiceId {
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                start_at: Some(at),
                looping: true,
                volume,
                ..Default::default()
            },
        )
        .unwrap()
}

#[test]
fn command_capture_replay_retimes_shared_musical_starts_and_stops() {
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let start = clock.schedule_beat(&run.audio, 0.01).unwrap();
    let stop = clock.schedule_beat(&run.audio, 0.035).unwrap();
    let first = play_at(&mut run, start.clone(), 0.3);
    let second = play_at(&mut run, start.offset_frames(37), 0.5);
    let absolute = play_at(&mut run, 240.into(), 0.2);
    run.audio
        .stop_at(first, stop.clone(), Fade::linear(0.001))
        .unwrap();
    run.audio.stop_at(second, stop, Fade::NONE).unwrap();
    run.audio.stop_at(absolute, 910.into(), Fade::NONE).unwrap();
    run.render(120);
    clock.set_bpm(60.0).unwrap();
    run.render(420);
    let frozen = start.dsp_sample();
    clock.set_bpm(240.0).unwrap();
    run.render(600);
    assert_eq!(start.dsp_sample(), frozen);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples[..240].iter().all(|sample| *sample == 0.0));
    assert!(
        run.samples[500..1000]
            .iter()
            .any(|sample| sample.abs() > 0.01)
    );
    drop(clock);
    drop(start);
    assert_eq!(replay(log, &[1, 37, 127]), run.samples);
}

#[test]
fn command_capture_replay_does_not_overwrite_a_queued_tempo_edit_with_old_start_metadata() {
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let start = clock.schedule_beat(&run.audio, 0.01).unwrap();
    clock.set_bpm(60.0).unwrap();
    assert_eq!(start.dsp_sample(), 240);
    let voice = play_at(&mut run, start.clone(), 1.0);
    run.render(600);
    assert_eq!(start.dsp_sample(), 480);
    assert!(run.samples[..960].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[960..].iter().any(|sample| sample.abs() > 0.01));
    run.audio
        .stop_at(voice, start.offset_frames(300), Fade::NONE)
        .unwrap();
    run.render(300);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log, &[13, 101]), run.samples);
}

#[test]
fn command_capture_replay_snapshot_trigger_freezes_a_shared_voice_deadline_before_late_tempo_dispatch()
 {
    use acacia_audio_mixer::mixer::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let start = clock.schedule_beat(&run.audio, 0.01).unwrap();
    play_at(&mut run, start.offset_frames(200), 1.0);
    let mix = SnapshotMix::new(
        std::iter::once_with(|| {
            SnapshotLayer::new(
                -12.0,
                [Ok(SnapshotRamp {
                    from_weight: 0.0,
                    to_weight: 1.0,
                    start_at: start.clone(),
                    duration_samples: 500,
                    shape: FadeShape::Linear,
                })]
                .into_iter(),
                &run.audio.memory(),
            )
        }),
        &run.audio.memory(),
    )
    .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusSnapshot {
            bus: BusId(0),
            mix: mix.clone(),
        })
        .unwrap();
    run.render(100);
    clock.set_bpm(60.0).unwrap();
    let delayed = run.rx.recv().unwrap();
    run.render(250);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        run.mixer.apply_command(delayed).unwrap()
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(start.dsp_sample(), 240);
    run.render(500);
    let mut disabled = mix;
    disabled.disable();
    run.audio
        .try_send(AudioCommand::SetBusSnapshot {
            bus: BusId(0),
            mix: disabled,
        })
        .unwrap();
    run.render(177);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples[..880].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[900..].iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(replay(log, &[23, 111]), run.samples);
}

#[test]
fn command_capture_replay_rejects_invalid_musical_identity_and_snapshot_weights() {
    use acacia_audio_mixer::mixer::snapshot_ramp::{SnapshotLayer, SnapshotMix, SnapshotRamp};
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let at = clock.schedule_beat(&run.audio, 0.01).unwrap();
    play_at(&mut run, at.clone(), 1.0);
    run.audio
        .try_send(AudioCommand::SetBusSnapshot {
            bus: BusId(0),
            mix: SnapshotMix::new(
                std::iter::once_with(|| {
                    SnapshotLayer::new(
                        -3.0,
                        [Ok(SnapshotRamp {
                            from_weight: 0.0,
                            to_weight: 1.0,
                            start_at: at,
                            duration_samples: 100,
                            shape: FadeShape::Linear,
                        })]
                        .into_iter(),
                        &run.audio.memory(),
                    )
                }),
                &run.audio.memory(),
            )
            .unwrap(),
        })
        .unwrap();
    run.render(500);
    capture.stop();
    let log = capture.snapshot();
    let mut invalid = log.clone();
    let RecordedAudioCommand::Playback { playback } = &mut invalid.commands[0].command else {
        panic!("playback")
    };
    let Some(RecordedScheduledTime::Musical { deadline, .. }) = &mut playback.start.start_at else {
        panic!("musical time")
    };
    deadline.id = 0;
    assert!(AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut invalid = log;
    let RecordedAudioCommand::Timed { command } = &mut invalid.commands[1].command else {
        panic!("timed command")
    };
    let RecordedTimedCommand::SetBusSnapshot { mix, .. } = command.as_mut() else {
        panic!("snapshot")
    };
    mix.layers[0].ramps[0].to_weight = 2.0;
    assert!(AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err());
}
