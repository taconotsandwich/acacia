use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_io::AudioInputMonitorOptions;
use acacia_audio_io::AudioInputSession;
use acacia_audio_io::engine::monitor_input;
#[cfg(test)]
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::types::AudioInputDiagnostics;
use acacia_audio_mixer::input::types::AudioInputOptions;
use acacia_audio_pcm::AudioTimestampSource;
use acacia_audio_pcm::recording::AudioRecordingOptions;

use super::*;
use crate::{Audio, AudioState};
use acacia_audio_core::{AudioClip, AudioClipData, AudioMemory, AudioVoiceId};
use acacia_audio_mixer::input::AudioInputOptionsInternal as _;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const RATE: u32 = 48_000;
const BLOCK: usize = 240;
const BLOCKS_PER_SECOND: usize = RATE as usize / BLOCK;
const SECONDS: usize = 60;

struct Session {
    audio: Audio,
    mixer: MixerEngine,
    commands: crossbeam_channel::Receiver<acacia_audio_mixer::command::AudioCommand>,
    input: AudioInputSession,
    writer: CaptureWriter,
    memory: AudioMemory,
}

impl Session {
    fn new() -> Self {
        let config = AudioMixerSettings {
            buffer_size: BLOCK as u32,
            physical_voices: 2,
            virtual_voices: 4,
            ..Default::default()
        };
        let (sender, commands) = crossbeam_channel::bounded(32);
        let audio = AudioState::new(sender, &config).into_audio();
        let memory = audio.memory();
        let clock = AudioState::of(&audio).clock_handle();
        let mut mixer = MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
        mixer.clock = Arc::clone(&clock);
        let (writer, reader) = capture_ring(BLOCK * 8, 1, RATE, clock, &memory).unwrap();
        let input = AudioInputSession::with_capture(reader, format(RATE, 1, RATE, 1)).unwrap();
        Self {
            audio,
            mixer,
            commands,
            input,
            writer,
            memory,
        }
    }

    fn apply_commands(&mut self) {
        for command in self.commands.try_iter() {
            self.mixer.apply_command(command).unwrap();
        }
    }

    fn backing(&mut self) -> (AudioClip, AudioVoiceId) {
        let samples: Arc<[f32]> = sine(RATE as usize * 2, 220.0, RATE, 1)
            .into_iter()
            .map(|sample| sample * 0.2)
            .collect();
        let clip = AudioClip::buffered(samples, RATE, 1, u64::from(RATE) * 2, 2.0);
        let voice = self
            .audio
            .play(
                &clip,
                &AudioPlayOptions {
                    pan: -1.0,
                    looping: true,
                    loop_region: Some(12_000..84_000),
                    time_stretch: AudioTimeStretchOptions {
                        tempo: 0.8,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        (clip, voice.id())
    }
}

fn microphone(frame: usize) -> f32 {
    (frame % 257) as f32 / 1024.0 - 0.125
}

#[test]
fn a_minute_of_recording_and_monitoring_survives_backing_edits_and_interruption() {
    let mut session = Session::new();
    let memory = session.memory.clone();
    let clock = AudioState::of(&session.audio).clock_handle();
    let (clip, backing) = session.backing();
    let position = AudioState::of(&session.audio).voice_monitor(backing).unwrap();
    let monitor = monitor_input(
        &mut session.input,
        &mut session.audio,
        &AudioInputMonitorOptions {
            latency_ms: 10,
            // Both sides share one test clock; preserve exact PCM here.
            drift: None,
            ..Default::default()
        },
    )
    .unwrap();
    AudioState::of_mut(&mut session.audio).set_pan(monitor, 1.0).unwrap();
    let recording = session
        .input
        .start_recording(AudioRecordingOptions {
            max_frames: RATE * SECONDS as u32,
        })
        .unwrap();
    session.apply_commands();
    let admitted = memory.usage(None).reserved_bytes;
    memory.set_limit(None, admitted).unwrap();
    let mut expected = Vec::with_capacity(RATE as usize * SECONDS);
    let mut captured = 0;
    let mut discontinuities = 0;
    let mut output = [0.0; BLOCK * 2];
    let mut read = [0.0; BLOCK];
    let mut previous_position = 0.0;
    let mut backing_energy = 0.0_f64;

    for block in 0..SECONDS * BLOCKS_PER_SECOND {
        let second = block / BLOCKS_PER_SECOND;
        let interrupted = second == 30;
        let paused_take = second == 10;
        if block % BLOCKS_PER_SECOND == 0 {
            recording.set_paused(paused_take).unwrap();
            if second == 30 {
                acacia_audio_io::session::Session::for_clock(&clock)
                    .interrupted(acacia_audio_io::AudioSessionReason::Interruption);
            } else if second == 31 {
                let revision = acacia_audio_io::session::Session::for_clock(&clock)
                    .interruption_ended(true)
                    .unwrap();
                acacia_audio_io::session::Session::for_clock(&clock).complete_resume(revision, Ok(()));
            }
            if second.is_multiple_of(4) {
                AudioState::of_mut(&mut session.audio)
                    .set_tempo(backing, [0.8, 1.25, 1.0][second / 4 % 3])
                    .unwrap();
                AudioState::of_mut(&mut session.audio)
                    .set_loop_region(backing, Some(12_000..84_000))
                    .unwrap();
                AudioState::of_mut(&mut session.audio).seek(backing, 0.5).unwrap();
            }
            session.apply_commands();
        }
        let input = std::array::from_fn::<_, BLOCK, _>(|offset| microphone(captured + offset));
        let before = clock.current_samples();
        let operations = measure_memory_operations(|| {
            session.writer.write(&input);
            session.mixer.render(&mut output, BLOCK, 2, RATE);
            clock.advance(BLOCK as u64);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(session.input.is_suspended(), interrupted);
        assert!(output.iter().all(|sample| sample.is_finite()));
        let span = session.input.read(&mut read).unwrap();
        if interrupted {
            assert_eq!(span.frames, 0);
            assert_eq!(clock.current_samples(), before);
            assert_eq!(position.position_seconds(), previous_position);
            assert!(output.iter().all(|sample| *sample == 0.0));
        } else {
            assert_eq!(span.frames, BLOCK);
            assert_eq!(span.source_frame, captured as u64);
            assert_eq!(span.dsp_sample, before);
            assert_eq!(read, input);
            discontinuities += usize::from(span.discontinuous);
            assert_eq!(clock.current_samples(), before + BLOCK as u64);
            if !paused_take {
                expected.extend_from_slice(&input);
            }
            if block > 4 && second != 31 {
                for (offset, frame) in output.as_chunks::<2>().0.iter().enumerate() {
                    let expected = microphone(captured - BLOCK + offset);
                    assert!(
                        (frame[1] - expected).abs() < 1e-6,
                        "monitor diverged at block {block}, frame {offset}: actual={}, expected={expected}, backing={}",
                        frame[1],
                        frame[0]
                    );
                    backing_energy += f64::from(frame[0] * frame[0]);
                }
            }
            captured += BLOCK;
        }
        previous_position = position.position_seconds();
        assert!((0.0..=2.0).contains(&previous_position));
        session.mixer.drain_reclaims();
    }

    assert_eq!(captured, RATE as usize * (SECONDS - 1));
    assert_eq!(discontinuities, 1);
    assert!(backing_energy > 100.0);
    assert_eq!(session.input.diagnostics(), AudioInputDiagnostics::default());
    assert_eq!(session.input.position().consumed, captured as u64);
    assert_eq!(memory.usage(None).reserved_bytes, admitted);
    let take = recording.finish();
    assert_eq!(take.status.frames, RATE as u64 * (SECONDS as u64 - 2));
    assert_eq!(take.status.dropped_frames, 0);
    assert_eq!(take.status.discontinuities, 1);
    assert!(!take.status.limit_reached);
    let AudioClipData::Buffer(samples) = acacia_audio_core::engine::clip_data(&take.clip) else {
        panic!("recorded clip must own buffered PCM")
    };
    assert_eq!(samples.as_ref(), expected);
    session
        .input
        .stop_monitor(&mut session.audio, AudioFade::IMMEDIATE)
        .unwrap();
    AudioState::of_mut(&mut session.audio)
        .stop(backing, AudioFade::IMMEDIATE)
        .unwrap();
    session.apply_commands();
    session.input.stop();
    drop((session, clip, position, take));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn selected_input_channel_is_shared_by_reads_subscribers_recordings_and_monitoring() {
    let mut session = Session::new();
    let options = AudioInputOptions {
        source_channel: Some(1),
        ..Default::default()
    };
    assert_eq!(options.capture_channels(2).unwrap(), 1);
    assert!(options.capture_channels(1).is_err());
    assert!(
        AudioInputOptions {
            source_channel: Some(64),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    let mut adapter = acacia_audio_io::input::native::convert::CaptureAdapter::new(
        acacia_audio_pcm::AudioPcmFormat {
            sample_rate: RATE,
            channels: 2,
        },
        acacia_audio_pcm::AudioPcmFormat {
            sample_rate: RATE,
            channels: 1,
        },
        options.source_channel,
        Some(&session.memory),
    )
    .unwrap();
    let mut subscription = session.input.subscribe_pcm(Default::default()).unwrap();
    assert_eq!(subscription.format().channels, 1);
    let recording = session
        .input
        .start_recording(AudioRecordingOptions {
            max_frames: BLOCK as u32 * 8,
        })
        .unwrap();
    let monitor = monitor_input(
        &mut session.input,
        &mut session.audio,
        &AudioInputMonitorOptions {
            latency_ms: 10,
            drift: None,
            ..Default::default()
        },
    )
    .unwrap();
    AudioState::of_mut(&mut session.audio).set_pan(monitor, 1.0).unwrap();
    session.apply_commands();
    let mut expected = Vec::new();
    for block in 0..8 {
        let start = block * BLOCK;
        let input: Vec<_> = (start..start + BLOCK)
            .flat_map(|frame| [1.0, microphone(frame)])
            .collect();
        adapter.push(
            &input,
            acacia_audio_pcm::CaptureTimestamp {
                host_time_nanos: start as u64 * 1_000_000_000 / u64::from(RATE),
                callback_delay_nanos: 0,
                source: AudioTimestampSource::Host,
            },
            |selected, time| session.writer.write_at(selected, time),
        );
        let mut read = [0.0; BLOCK];
        let span = session.input.read(&mut read).unwrap();
        assert_eq!(span.frames, BLOCK);
        assert_eq!(span.source_frame, start as u64);
        let mut observed = [0.0; BLOCK];
        let subscribed = subscription.read(&mut observed).unwrap();
        assert_eq!(subscribed.frames, BLOCK);
        assert_eq!(subscribed.source_frame, span.source_frame);
        assert_eq!(observed, read);
        assert!(
            read.iter()
                .enumerate()
                .all(|(offset, sample)| *sample == microphone(start + offset))
        );
        expected.extend_from_slice(&read);
        let mut output = [0.0; BLOCK * 2];
        session.mixer.render(&mut output, BLOCK, 2, RATE);
        AudioState::of(&session.audio).clock_handle().advance(BLOCK as u64);
        if block > 4 {
            assert!(output.as_chunks::<2>().0.iter().enumerate().all(|(offset, frame)| {
                (frame[1] - microphone(start - BLOCK + offset)).abs() < 1e-6 && frame[0].abs() < 1e-6
            }));
        }
    }
    let take = recording.finish();
    assert_eq!(take.clip.channels, 1);
    assert_eq!(take.status.frames, expected.len() as u64);
    let AudioClipData::Buffer(samples) = acacia_audio_core::engine::clip_data(&take.clip) else {
        panic!("buffered recording")
    };
    assert_eq!(samples.as_ref(), expected);
}
