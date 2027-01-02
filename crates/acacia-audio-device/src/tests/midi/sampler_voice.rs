use super::*;
use crate::AudioState;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_midi::MidiQueueOptions;
use acacia_audio_midi::bank::MidiArticulation;
use acacia_audio_midi::bank::MidiBankOptions;
#[cfg(test)]
use acacia_audio_midi::bank::MidiSampleBank;
use acacia_audio_midi::file::MidiFile;
use acacia_audio_midi::file::MidiFileOptions;
#[cfg(test)]
use acacia_audio_midi::file::MidiFileTimeline;
use acacia_audio_midi::message::MidiMessage;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};

fn controls() -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        buffer_size: 32,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    (AudioState::new(tx, &config), MixerEngine::new_from_config(&config), rx)
}

fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

fn render(mixer: &mut MixerEngine, output: &mut [f32]) {
    mixer.render(output, output.len(), 1, 48000);
    mixer.advance_clock(output.len() as u64);
}

fn send(audio: &AudioState, voice: AudioVoiceId, bytes: &[u8], sample: u64) {
    audio
        .send_midi(voice, MidiMessage::new(bytes).unwrap(), sample)
        .unwrap();
}

fn instrument() -> MidiSampleBank {
    MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(vec![1.0].into(), 48000, 1, 1, 1.0 / 48000.0)],
        acacia_audio_midi::engine::bank_instruments(&bank(vec![region()], MidiArticulation::default())).to_vec(),
        MidiBankOptions::default(),
    )
    .unwrap()
}

#[test]
fn sampler_voice_scheduling_pause_message_retirement_and_key_off_do_not_allocate() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(
            &instrument(),
            None,
            MidiSamplerOptions {
                max_voices: 4,
                ..Default::default()
            },
            &AudioPlayOptions {
                start_at: Some(10.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.midi_sampler_monitor(voice).unwrap();
    let playback = audio.voice_monitor(voice).unwrap();
    send(&audio, voice, &[0xb0, 7, 127], 10);
    send(&audio, voice, &[0xb0, 10, 0], 10);
    send(&audio, voice, &[0x90, 60, 127], 14);
    send(&audio, voice, &[0x80, 60, 0], 24);
    let mut output = [0.0; 32];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(output[..14].iter().all(|v| *v == 0.0));
    assert!(output[14..24].iter().all(|v| *v > 0.0));
    assert!(output[24..].iter().all(|v| *v == 0.0));
    assert_eq!(monitor.read().messages, 4);
    assert_eq!(monitor.read().late_messages, 0);
    assert!((playback.position_seconds() - 22.0 / 48000.0).abs() < 1e-9);

    audio.pause(voice).unwrap();
    send(&audio, voice, &[0x90, 60, 127], 40);
    apply(&mut mixer, &rx);
    let paused = monitor.read();
    render(&mut mixer, &mut output);
    assert_eq!(monitor.read(), paused);
    assert_eq!(output, [0.0; 32]);
    audio.resume(voice).unwrap();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(output.iter().all(|v| *v > 0.0));
    assert_eq!(monitor.read().late_messages, 1);
    audio.key_off(voice).unwrap();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(monitor.read().active_notes, 0);
    assert!(playback.read().state.is_terminal());
}

#[test]
fn sampler_queue_count_and_bytes_reject_without_retiring_payloads_on_callback() {
    for queue in [
        MidiQueueOptions {
            capacity: 1,
            max_bytes: 100,
        },
        MidiQueueOptions {
            capacity: 4,
            max_bytes: 3,
        },
    ] {
        let (mut audio, mut mixer, rx) = controls();
        let voice = audio
            .play_midi(
                &instrument(),
                None,
                MidiSamplerOptions {
                    max_voices: 2,
                    queue,
                    ..Default::default()
                },
                &AudioPlayOptions::default(),
            )
            .unwrap();
        let monitor = audio.midi_sampler_monitor(voice).unwrap();
        send(&audio, voice, &[0x90, 60, 127], 64);
        send(&audio, voice, &[0x90, 62, 127], 64);
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| apply(&mut mixer, &rx));
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert_eq!(monitor.read().pending_messages, 1);
        assert_eq!(monitor.read().rejected_messages, 1);
        audio.clear_midi_messages(voice).unwrap();
        send(&audio, voice, &[0x90, 64, 127], 0);
        let mut output = [0.0; 32];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            render(&mut mixer, &mut output);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert_eq!(monitor.read().messages, 1);
        assert_eq!(monitor.read().pending_messages, 0);
        assert_eq!(monitor.read().active_notes, 1);
        audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
        // The message follows the stop in the same command batch: its voice
        // has already gone, so the complete payload must be reclaimed later.
        send(&audio, voice, &[0x90, 65, 127], 0);
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| apply(&mut mixer, &rx));
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
}

#[test]
fn sampler_musical_deadlines_move_with_tempo_and_keep_deadline_order() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(
            &instrument(),
            None,
            MidiSamplerOptions {
                max_voices: 2,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let mut beats = BeatClock::new(audio.clock_handle());
    let at = beats.schedule_beat(&audio, 0.00025).unwrap();
    assert_eq!(at.deadline_sample(), 6);
    audio
        .send_midi(voice, MidiMessage::new(&[0x90, 60, 127]).unwrap(), at.clone())
        .unwrap();
    send(&audio, voice, &[0x80, 60, 0], 10);
    beats.set_bpm(60.0).unwrap();
    apply(&mut mixer, &rx);
    assert_eq!(at.deadline_sample(), 12);
    let mut output = [0.0; 32];
    render(&mut mixer, &mut output);
    assert!(output[..12].iter().all(|v| *v == 0.0));
    assert!(output[12..].iter().all(|v| *v > 0.0));
    assert_eq!(audio.midi_sampler_monitor(voice).unwrap().read().active_notes, 1);
}

#[test]
fn rendered_midi_freezes_shared_deadlines_before_a_delayed_tempo_edit_is_applied() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(
            &instrument(),
            None,
            MidiSamplerOptions {
                max_voices: 2,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let mut beats = BeatClock::new(audio.clock_handle());
    let at = beats.schedule_beat(&audio, 0.00025).unwrap();
    audio
        .send_midi(voice, MidiMessage::new(&[0x90, 60, 127]).unwrap(), at.clone())
        .unwrap();
    audio
        .send_midi(voice, MidiMessage::new(&[0x80, 60, 0]).unwrap(), at.offset_frames(60))
        .unwrap();
    apply(&mut mixer, &rx);
    beats.set_bpm(60.0).unwrap();
    let delayed_update = rx.recv().unwrap();
    let mut output = [0.0; 32];
    render(&mut mixer, &mut output);
    mixer.apply_command(delayed_update).unwrap();
    assert_eq!(at.deadline_sample(), 6);
    render(&mut mixer, &mut output);
    render(&mut mixer, &mut output);
    assert!(output[..2].iter().all(|value| *value > 0.0));
    assert!(output[2..].iter().all(|value| *value == 0.0));
}

fn short_file() -> MidiFileTimeline {
    let track = [
        0, 0xb0, 7, 127, 0, 0xb0, 10, 0, 8, 0x90, 60, 127, 8, 0x80, 60, 0, 8, 0xff, 0x2f, 0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x5d\xc0MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap()
    .create_timeline(0, 48000)
    .unwrap()
}

#[test]
fn file_end_clears_live_input_without_allowing_queued_notes_to_revive_playback() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(
            &instrument(),
            Some(&short_file()),
            MidiSamplerOptions {
                max_voices: 2,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let monitor = audio.midi_sampler_monitor(voice).unwrap();
    let playback = audio.voice_monitor(voice).unwrap();
    send(&audio, voice, &[0x90, 60, 127], 24);
    send(&audio, voice, &[0x90, 64, 127], 25);
    apply(&mut mixer, &rx);
    let mut output = [0.0; 32];
    let memory =
        acacia_benchmark_support::counting_alloc::measure_memory_operations(|| render(&mut mixer, &mut output));
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(output[8..16].iter().all(|value| *value > 0.0));
    assert!(output[16..].iter().all(|value| *value == 0.0));
    assert_eq!(monitor.read().pending_messages, 0);
    assert_eq!(monitor.read().active_notes, 0);
    assert!(playback.read().state.is_terminal());
}

#[test]
fn paused_file_seek_chases_notes_and_reclaims_replaced_sampler_off_callback() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(
            &instrument(),
            Some(&short_file()),
            MidiSamplerOptions {
                max_voices: 2,
                looping: true,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let monitor = audio.midi_sampler_monitor(voice).unwrap();
    let playback = audio.voice_monitor(voice).unwrap();
    audio.pause(voice).unwrap();
    apply(&mut mixer, &rx);
    audio.seek_midi(voice, 12).unwrap();
    audio.seek_midi(voice, 10).unwrap();
    let mut output = [0.0; 32];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        for _ in 0..4 {
            render(&mut mixer, &mut output);
        }
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(monitor.read().active_notes, 1);
    assert_eq!(monitor.read().position_frames, 10);
    assert!((playback.position_seconds() - 10.0 / 48000.0).abs() < 1e-9);
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut output);
    assert!(output[1..6].iter().any(|value| *value > 0.0));
    assert!(output[6..22].iter().all(|value| *value == 0.0));
    assert!(audio.seek_midi(voice, 25).is_err());
}

#[test]
fn file_voice_renders_exact_events_loops_and_live_controls_override_equal_file_deadlines() {
    let (mut audio, mut mixer, rx) = controls();
    let file = short_file();
    assert_eq!(file.info().duration_frames, 24);
    let voice = audio
        .play_midi(
            &instrument(),
            Some(&file),
            MidiSamplerOptions {
                max_voices: 2,
                looping: true,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    send(&audio, voice, &[0xb0, 7, 0], 0);
    apply(&mut mixer, &rx);
    let mut output = [0.0; 32];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.0; 32]);
    render(&mut mixer, &mut output);
    assert!(output[..8].iter().all(|v| *v > 0.0));
    assert!(output[8..24].iter().all(|v| *v == 0.0));
    assert!(output[24..].iter().all(|v| *v > 0.0));
    let monitor = audio.midi_sampler_monitor(voice).unwrap();
    assert_eq!(monitor.read().loop_count, 2);
    audio.set_midi_looping(voice, false).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut output);
    assert!(audio.voice_monitor(voice).unwrap().read().state.is_terminal());
    assert_eq!(monitor.read().active_notes, 0);
}

#[test]
fn sampler_rejects_foreign_clocks_bad_limits_and_clip_transport_options_before_enqueue() {
    let (mut audio, _mixer, rx) = controls();
    let bank = instrument();
    for sampler in [
        MidiSamplerOptions {
            max_voices: 0,
            ..Default::default()
        },
        MidiSamplerOptions {
            device_id: 127,
            ..Default::default()
        },
        MidiSamplerOptions {
            looping: true,
            ..Default::default()
        },
        MidiSamplerOptions {
            max_message_bytes: 1_048_576,
            ..Default::default()
        },
    ] {
        assert!(
            audio
                .play_midi(&bank, None, sampler, &AudioPlayOptions::default())
                .is_err()
        );
    }
    assert!(
        audio
            .play_midi(
                &bank,
                Some(&short_file()),
                Default::default(),
                &AudioPlayOptions {
                    start_time: 1.0,
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(rx.is_empty());
    let voice = audio
        .play_midi(
            &bank,
            None,
            MidiSamplerOptions {
                max_voices: 2,
                ..Default::default()
            },
            &AudioPlayOptions::default(),
        )
        .unwrap();
    drop(rx.recv().unwrap());
    let (other, _mixer, _other_rx) = controls();
    let mut beats = BeatClock::new(other.clock_handle());
    let foreign = beats.schedule_beat(&other, 1.0).unwrap();
    assert!(
        audio
            .send_midi(voice, MidiMessage::new(&[0x90, 60, 127]).unwrap(), foreign)
            .is_err()
    );
    assert!(audio.set_midi_looping(voice, true).is_err());
    assert!(audio.seek(voice, 1.0).is_err());
    assert!(rx.is_empty());
}

#[test]
fn sampler_messages_at_each_byte_budget_are_sent_and_one_byte_over_is_refused() {
    let sysex = |bytes: u8| -> Vec<u8> {
        let mut message: Vec<u8> = (0..bytes).collect();
        message[0] = 0xf0;
        message[usize::from(bytes) - 1] = 0xf7;
        message
    };
    for (max_message_bytes, max_bytes) in [(8, 64), (64, 8)] {
        let (mut audio, _mixer, rx) = controls();
        let voice = audio
            .play_midi(
                &instrument(),
                None,
                MidiSamplerOptions {
                    max_voices: 1,
                    queue: MidiQueueOptions { capacity: 4, max_bytes },
                    max_message_bytes,
                    ..Default::default()
                },
                &AudioPlayOptions::default(),
            )
            .unwrap();
        drop(rx.recv().unwrap());

        send(&audio, voice, &sysex(8), 0);
        assert!(matches!(rx.try_recv(), Ok(AudioCommand::SendMidi { .. })));
        assert!(audio.send_midi(voice, MidiMessage::new(&sysex(9)).unwrap(), 0).is_err());
        assert!(rx.is_empty());
    }
}

#[cfg(feature = "script-bridge")]
#[test]
fn sampler_borrowed_messages_reserve_before_copying_and_release_failed_commands() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_midi(&instrument(), None, Default::default(), &AudioPlayOptions::default())
        .unwrap();
    apply(&mut mixer, &rx);
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            audio.send_midi_bytes(voice, &[0x90, 60, 127], 0.into()),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(rx.is_empty());
    memory.set_limit(None, baseline + 3).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        audio.send_midi_bytes(voice, &[0x90, 60, 127], 0.into()).unwrap();
    });
    assert_eq!(operations.allocated_bytes, 3);
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 3);
    drop(rx.try_recv().unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(rx);
    assert!(audio.send_midi_bytes(voice, &[0x90, 61, 127], 0.into()).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}
