use super::*;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::clock::beat_clock::BeatClock;
use acacia_audio_device::command_capture::AudioCommandCapture;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_mixer::clock::ScheduledTime;
use acacia_audio_mixer::clock::deadline::ScheduledTimeInternal;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedPendingSeek;
use acacia_audio_mixer::command_capture::RecordedPreparedCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::midi::bank::MidiArticulation;
use acacia_audio_mixer::midi::bank::MidiEnvelope;
use acacia_audio_mixer::midi::bank::MidiInstrument;
use acacia_audio_mixer::midi::bank::MidiRegion;
use acacia_audio_mixer::midi::bank::MidiSampleBank;
use acacia_audio_mixer::midi::bank::MidiSampleLoop;
use acacia_audio_mixer::midi::bank::MidiSampleOptions;
use acacia_audio_mixer::midi::file::MidiFile;
use acacia_audio_mixer::midi::file::MidiFileTimeline;
use acacia_audio_mixer::midi::message::MidiMessage;
use acacia_audio_mixer::midi::sampler::MidiSamplerOptions;
use acacia_audio_mixer::sampler::SamplerInternal;
use acacia_audio_mixer::state::options::PlayOptions;

fn bank() -> MidiSampleBank {
    let sample = clip();
    let art = MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 0.0037,
            decay_seconds: 0.0357,
            sustain: 0.7,
            release_seconds: 0.013,
            ..Default::default()
        },
        pitch: MidiEnvelope {
            attack_seconds: 0.0173,
            decay_seconds: 0.0331,
            sustain: 0.47,
            release_seconds: 0.0141,
            ..Default::default()
        },
        pitch_envelope_cents: 273.1,
        lfo_pitch_cents: 17.3,
        mod_wheel_pitch_cents: 51.7,
        lfo_gain_db: -3.1,
        ..Default::default()
    };
    MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![sample.clone(), sample],
        vec![MidiInstrument {
            bank: 0,
            program: 0,
            drums: false,
            name: "shared sample".into(),
            articulation: art,
            regions: vec![MidiRegion {
                keys: Default::default(),
                velocities: Default::default(),
                sample: 1,
                sample_options: MidiSampleOptions {
                    fine_tune_cents: 3.7,
                    loop_region: Some(MidiSampleLoop {
                        start_frame: 17,
                        length_frames: 211,
                    }),
                    ..Default::default()
                },
                key_group: 0,
                self_non_exclusive: true,
                articulation: None,
            }],
        }],
        Default::default(),
    )
    .unwrap()
}

fn file() -> MidiFileTimeline {
    let track = [
        0, 0xb0, 7, 120, 0, 0xb0, 1, 93, 0, 0xe0, 1, 75, 0, 0x90, 60, 110, 30, 0xb0, 64, 127, 17,
        0x80, 60, 0, 20, 0xf0, 4, 0x7f, 0x7f, 4, 1, 11, 0xf7, 3, 0, 48, 0xf7, 10, 0x90, 64, 75, 15,
        0xb0, 64, 0, 25, 0x80, 64, 0, 127, 0xff, 0x2f, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x5d\xc0MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        Default::default(),
    )
    .unwrap()
    .timeline(0, 48000)
    .unwrap()
}

fn play(run: &mut Run, at: Option<ScheduledTime>) -> VoiceId {
    run.audio
        .play_midi(
            &bank(),
            Some(&file()),
            MidiSamplerOptions {
                max_voices: 4,
                looping: true,
                ..Default::default()
            },
            &PlayOptions {
                volume: 0.37,
                start_at: at,
                ..Default::default()
            },
        )
        .unwrap()
}

fn send(run: &Run, id: VoiceId, bytes: &[u8], at: impl Into<ScheduledTime>) {
    run.audio
        .send_midi(id, MidiMessage::new(bytes).unwrap(), at)
        .unwrap();
}

fn finish(mut run: Run, capture: AudioCommandCapture) -> AudioCommandCaptureLog {
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    for chunks in [&[1, 17, 113][..], &[2048][..]] {
        let actual = replay(log.clone(), chunks);
        assert_eq!(actual.len(), expected.len());
        for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "sample {index}: {actual} != {expected}"
            );
        }
    }
    log
}

#[test]
fn midi_playback_and_seek_commands_replay_files_and_live_input() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let id = play(&mut run, None);
    send(&run, id, &[0x90, 67, 93], 101);
    send(&run, id, &[0x80, 67, 0], 183);
    run.render(71);
    run.audio.seek_midi(id, 119).unwrap();
    send(&run, id, &[0xb0, 10, 117], 123);
    run.render(233);
    run.audio.set_playback_rate(id, 1.13).unwrap();
    run.render(417);
    run.audio.set_midi_looping(id, false).unwrap();
    run.render(1100);
    let log = finish(run, capture);
    assert!(log.commands.iter().any(|command| matches!(&command.command,
        RecordedAudioCommand::Prepared { command } if matches!(command.as_ref(),
            RecordedPreparedCommand::ReplaceMidi { .. }))));
}

#[test]
fn midi_checkpoints_preserve_notes_pedals_envelopes_partial_sysex_and_loop_state() {
    for frame in [0, 1, 34, 70, 120, 400] {
        for paused in [false, true] {
            let mut run = Run::new();
            let id = play(&mut run, None);
            run.render(frame);
            if paused {
                run.audio.pause(id).unwrap();
            }
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(19);
            if paused {
                run.audio.resume(id).unwrap();
            }
            run.render(17);
            send(&run, id, &[0xe0, 0, 83], frame as u64 + 93);
            run.render(713);
            run.audio.key_off(id).unwrap();
            run.render(777);
            finish(run, capture);
        }
    }
}

#[test]
fn midi_checkpoint_keeps_both_samplers_during_seek_and_rebinds_the_monitor() {
    for paused in [false, true] {
        let mut run = Run::new();
        let id = play(&mut run, None);
        run.render(87);
        run.audio.seek_midi(id, 73).unwrap();
        send(&run, id, &[0x90, 65, 111], 198);
        if paused {
            run.audio.pause(id).unwrap();
        }
        run.render(17);
        assert!(
            run.mixer
                .active_voices
                .get(&id)
                .unwrap()
                .pending_seek
                .is_some()
        );
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(23);
        if paused {
            run.audio.resume(id).unwrap();
        }
        run.render(517);
        let log = finish(run, capture);
        let state = log.checkpoint.as_ref().unwrap();
        let voice = &state.active.iter().flatten().next().unwrap().voice;
        assert!(matches!(
            voice.transport.seek,
            Some(RecordedPendingSeek::Midi { .. })
        ));
        let mut context = super::voice_history::context(&Run::new());
        let prepared = voice
            .clone()
            .rehost::<RuntimeHost>()
            .prepare(&SpeakerLayout::stereo(), 48000, &mut context)
            .unwrap();
        let acacia_audio_mixer::mixer::state::VoiceSampleSource::Midi(current) =
            &prepared.sample_source
        else {
            panic!()
        };
        let acacia_audio_mixer::mixer::state::playhead::SeekTarget::Midi(next) =
            &prepared.pending_seek.as_ref().unwrap().target
        else {
            panic!()
        };
        next.publish();
        assert_eq!(current.monitor().read(), next.monitor().read());
    }
}

#[test]
fn midi_checkpoint_preserves_scheduled_and_virtualized_voices() {
    let mut run = Run::configured(AudioConfig {
        buffer_size: 64,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    });
    let first = play(&mut run, None);
    let second = play(&mut run, None);
    play(&mut run, Some(211.into()));
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(73);
    run.audio.stop(first, Fade::NONE).unwrap();
    run.render(137);
    run.audio.stop(second, Fade::NONE).unwrap();
    run.render(317);
    let log = finish(run, capture);
    assert_eq!(
        log.checkpoint.unwrap().scheduled.iter().flatten().count(),
        1
    );
}

#[test]
fn midi_checkpoint_live_queue_shares_retimed_and_frozen_musical_deadlines() {
    let mut run = Run::new();
    let id = run
        .audio
        .play_midi(
            &bank(),
            None,
            MidiSamplerOptions {
                max_voices: 4,
                ..Default::default()
            },
            &PlayOptions::default(),
        )
        .unwrap();
    let mut beats = BeatClock::new(run.audio.clock_handle());
    let at = beats.schedule_beat(&run.audio, 0.01).unwrap();
    send(&run, id, &[0x90, 60, 111], at.clone());
    send(&run, id, &[0x80, 60, 0], at.offset_frames(170));
    run.render(31);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(17);
    beats.set_bpm(240.0).unwrap();
    run.render(113);
    assert_eq!(at.dsp_sample(), 144);
    beats.set_bpm(60.0).unwrap();
    run.render(317);
    assert_eq!(at.dsp_sample(), 144);
    run.render(1000);
    finish(run, capture);
}

#[test]
fn midi_checkpoint_rejects_invalid_assets_decoder_notes_cursors_and_queue_state() {
    let mut run = Run::new();
    let id = play(&mut run, None);
    send(&run, id, &[0xb0, 10, 77], 500);
    run.render(70);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(31);
    let log = finish(run, capture);
    for fault in 0..25 {
        let mut broken = log.clone();
        let voice = &mut broken
            .checkpoint
            .as_mut()
            .unwrap()
            .active
            .iter_mut()
            .flatten()
            .next()
            .unwrap()
            .voice;
        let RecordedSource::Midi { sampler } = &mut voice.playback.source else {
            panic!()
        };
        let mut value = serde_json::to_value(sampler.as_ref()).unwrap();
        use serde_json::json;
        match fault {
            0 => value["channels"][0]["bank"] = json!(65535),
            1 => value["notes"][0]["instrument"] = json!(99999),
            2 => value["notes"][0]["region"] = json!(99999),
            3 => value["notes"][0]["position_bits"] = json!((-1.0_f64).to_bits()),
            4 => value["notes"][0]["amplitude"]["age"] = json!(99999),
            5 => value["notes"][0]["amplitude"]["release_bits"] = json!((-1.0_f64).to_bits()),
            6 => value["decoder"]["bytes"][0] = json!(255),
            7 => value["cursor"]["next"] = json!(99999),
            8 => value["cursor"]["timeline"]["sample_rate"] = json!(44100),
            9 => value["cursor"]["timeline"]["tracks"][0]["events"][0]["tick"] = json!(99999),
            10 => value["bank"]["samples"][1]["shared"] = json!(1),
            11 => value["bank"]["samples"][0]["channels"] = json!(0),
            12 => value["bank"]["instruments"][0]["regions"][0]["sample"] = json!(99999),
            13 => value["queue"]["packets"][0]["message"] = json!([144, 255, 99]),
            14 => value["queue"]["packets"][0]["slot"] = json!(99999),
            15 => {
                let mut packet = value["queue"]["packets"][0].clone();
                packet["slot"] = json!(1);
                value["queue"]["packets"]
                    .as_array_mut()
                    .unwrap()
                    .push(packet);
            }
            16 => value["options"]["max_voices"] = json!(256),
            17 => value["master_gain"] = json!(1.1),
            18 => value["file_ended"] = json!(true),
            19 => value["notes"][0]["amplitude"]["released_bits"] = json!([0, 0.5_f64.to_bits()]),
            20 => value["notes"][0]["position_bits"] = json!(f64::NAN.to_bits()),
            21 => value["notes"][0]["amplitude"]["sustain_bits"] = json!(f64::INFINITY.to_bits()),
            22 => value["elapsed"] = json!(u64::MAX),
            23 => value["cursor"]["next"] = json!(0),
            24 => value["elapsed"] = json!(0),
            _ => unreachable!(),
        }
        if let Ok(replacement) = serde_json::from_value(value) {
            *sampler = replacement;
            assert!(
                AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
                    .is_err(),
                "fault {fault}"
            );
        }
    }
}

#[test]
fn midi_checkpoint_retains_shared_pcm_once_and_enforces_its_memory_budget() {
    let data: std::sync::Arc<[f32]> = (0..48000 * 2)
        .map(|index| (index as f32 * 0.013).sin() * 0.1)
        .collect();
    let weak = std::sync::Arc::downgrade(&data);
    let sample = AudioClip::buffered(data, 48000, 2, 48000, 1.0);
    let source = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![sample.clone(), sample],
        bank().instruments().to_vec(),
        Default::default(),
    )
    .unwrap();
    assert_eq!(source.decoded_bytes(), 48000 * 2 * 4);
    let mut run = Run::new();
    let id = run
        .audio
        .play_midi(
            &source,
            Some(&file()),
            MidiSamplerOptions {
                max_voices: 2,
                looping: true,
                ..Default::default()
            },
            &PlayOptions::default(),
        )
        .unwrap();
    run.render(91);
    let refused = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 256 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.render(17);
    refused.stop();
    assert_eq!(
        refused.snapshot().status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
    run.audio.seek_midi(id, 119).unwrap();
    run.render(13);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 512 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(173);
    run.audio.stop(id, Fade::NONE).unwrap();
    run.render(31);
    capture.stop();
    let expected = std::mem::take(&mut run.samples);
    drop(source);
    drop(run);
    assert!(weak.upgrade().is_some());
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(log.status.checkpoint_bytes < 512 * 1024);
    let first = serde_json::to_vec(&log).unwrap();
    assert_eq!(first, serde_json::to_vec(&capture.snapshot()).unwrap());
    let voice = &log
        .checkpoint
        .as_ref()
        .unwrap()
        .active
        .iter()
        .flatten()
        .next()
        .unwrap()
        .voice;
    let RecordedSource::Midi { sampler } = &voice.playback.source else {
        panic!()
    };
    let mut schedule = acacia_audio_mixer::clock::deadline::recording::ReplaySchedule::new(
        std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(48000)),
        &acacia_audio_core::AudioMemory::default(),
    );
    let restored = sampler
        .clone()
        .prepare(
            48000,
            &mut schedule,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
    assert_eq!(restored.capture_bank().decoded_bytes(), 48000 * 2 * 4);
    drop(capture);
    assert!(weak.upgrade().is_none());
    let actual = replay(log, &[1, 17, 211]);
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual.to_bits(), expected.to_bits(), "sample {index}");
    }
    assert_eq!(actual.len(), expected.len());
}
