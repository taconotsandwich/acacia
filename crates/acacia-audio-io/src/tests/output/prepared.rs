use super::*;
use acacia_audio_clock::transport::{RuntimeSender, runtime_channel};
use acacia_audio_core::VoiceId;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart, config::AudioConfig};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use acacia_audio_voice::{
    voice::monitor::PlaybackState, voice::monitor::VoiceMonitor, voice::source::VoiceSource,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

#[cfg(not(target_arch = "wasm32"))]
#[path = "wake.rs"]
mod wake;

pub(super) fn bridge(
    frames: usize,
) -> (
    RenderProducer,
    PreparedConsumer,
    RuntimeSender<RuntimeAudioCommand>,
    AudioRuntimeControl,
) {
    bridge_with_callback(frames, frames)
}

fn bridge_with_callback(
    frames: usize,
    callback_frames: usize,
) -> (
    RenderProducer,
    PreparedConsumer,
    RuntimeSender<RuntimeAudioCommand>,
    AudioRuntimeControl,
) {
    let config = AudioConfig {
        buffer_size: frames as u32,
        physical_voices: 2,
        ..Default::default()
    };
    let (sender, receiver) = runtime_channel(32);
    let control = AudioRuntimeControl::new(Default::default());
    let (reclaim_tx, reclaim_rx) = reclaim_channel(2, &control.memory).unwrap();
    control.begin_generation();
    let mixer = MixerEngine::new_realtime(
        &config,
        AudioDiagnostics::default(),
        reclaim_tx,
        &control.memory,
    )
    .unwrap();
    let (mut producer, consumer, _) = RenderProducer::new(
        mixer,
        receiver,
        reclaim_rx,
        control.clone(),
        frames,
        callback_frames,
        1,
    )
    .unwrap();
    producer.activate();
    (producer, consumer, sender, control)
}

#[test]
fn small_device_quanta_preserve_two_configured_blocks_of_prepared_audio() {
    let (mut producer, mut consumer, sender, control) = bridge_with_callback(512, 128);
    play(
        &sender,
        &control,
        vec![0.25; 2048],
        48_000,
        VoiceStart::default(),
    );
    producer.pump();
    let mut output = [0.0; 128];
    for _ in 0..8 {
        assert_eq!(consumer.render(&mut output), 0);
        assert_eq!(output, [0.25; 128]);
    }
    assert_eq!(consumer.render(&mut output), 128);
    assert_eq!(output, [0.0; 128]);
}

#[test]
fn small_device_quanta_report_their_actual_duration_in_the_latency_estimate() {
    let (mut producer, mut consumer, _, _) = bridge_with_callback(512, 128);
    producer.pump();
    consumer.render(&mut [0.0; 128]);
    producer.pump();
    assert_eq!(consumer.clock.output_latency_frames(), 896 + 128);
}

pub(super) fn play(
    sender: &RuntimeSender<RuntimeAudioCommand>,
    control: &AudioRuntimeControl,
    samples: Vec<f32>,
    rate: u32,
    start: VoiceStart,
) {
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: samples.into(),
                clip_sample_rate: rate,
                clip_channels: 1,
                start,
            },
        })
        .unwrap();
}

#[test]
fn consumer_copies_prepared_pitch_conversion_and_delivers_completion_after_consumption() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let monitor = VoiceMonitor::new(
        &[0.0, 4.0 / 24_000.0],
        24_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play(
        &sender,
        &control,
        vec![0.25; 16],
        24_000,
        VoiceStart {
            playback_rate: 2.0,
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.pump();
    assert_eq!(consumer.clock.current_samples(), 0);
    assert_eq!(monitor.read().state, PlaybackState::Pending);
    let mut output = [0.0; 8];
    assert_eq!(
        measure_memory_operations(|| {
            assert_eq!(consumer.render(&mut output), 0);
        }),
        MemoryOperations::default()
    );
    assert_eq!(output, [0.25; 8]);
    producer.pump();
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 0);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 4);
    consumer.render(&mut output);
    assert_eq!(monitor.read().state, PlaybackState::Finished);
    producer.pump();
    assert_eq!(monitor.read().state, PlaybackState::Finished);
    assert_eq!(monitor.read().dsp_sample, 16);
}

#[test]
fn pause_preserves_queued_audio_and_output_clock() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    play(
        &sender,
        &control,
        (0..32).map(|n| n as f32).collect(),
        48_000,
        VoiceStart::default(),
    );
    producer.pump();
    let mut first = [0.0; 3];
    consumer.render(&mut first);
    assert_eq!(first, [0.0, 1.0, 2.0]);
    consumer.clock.set_paused(true);
    producer.pump();
    let mut output = [1.0; 5];
    consumer.render(&mut output);
    assert_eq!(output, [0.0; 5]);
    assert_eq!(consumer.clock.current_samples(), 3);
    consumer.clock.set_paused(false);
    consumer.render(&mut output);
    assert_eq!(output, [3.0, 4.0, 5.0, 6.0, 7.0]);
    assert_eq!(consumer.clock.current_samples(), 8);
}

#[test]
fn generation_change_discards_prepared_audio_without_callback_destruction() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let monitor = VoiceMonitor::default();
    play(
        &sender,
        &control,
        vec![0.5; 32],
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.pump();
    control.begin_generation();
    let mut output = [1.0; 8];
    assert_eq!(
        measure_memory_operations(|| {
            consumer.render(&mut output);
        }),
        MemoryOperations::default()
    );
    assert_eq!(output, [0.0; 8]);
    producer.pump();
    assert_eq!(monitor.read().state, PlaybackState::Stopped);
    consumer.render(&mut output);
    assert_eq!(output, [0.0; 8]);
}

#[test]
fn producer_starvation_keeps_device_time_and_resumes_from_the_unplayed_source() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    play(
        &sender,
        &control,
        (0..64).map(|n| n as f32).collect(),
        48_000,
        VoiceStart::default(),
    );
    producer.pump();
    let mut output = [0.0; 24];
    assert_eq!(consumer.render(&mut output), 8);
    assert_eq!(consumer.clock.current_samples(), 24);
    assert_eq!(&output[16..], &[0.0; 8]);
    producer.pump();
    let mut resumed = [0.0; 8];
    assert_eq!(consumer.render(&mut resumed), 0);
    assert_eq!(resumed, [16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0]);
}

#[test]
fn streaming_pitch_changes_publish_only_the_pcm_consumed_by_the_device() {
    let (mut producer, mut consumer, sender, control) = bridge(64);
    let (mut source, stream) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    let observed = stream.monitor();
    source.write_interleaved(&[0.25; 2048]);
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayStream {
                voice_id: VoiceId(1),
                stream,
                release: None,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    producer.pump();
    let before = observed.cursor().unwrap().consumed_frames;
    assert_eq!(before, 0);
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::SetVoicePlaybackRate {
                voice_id: VoiceId(1),
                playback_rate: 1.5,
            },
        })
        .unwrap();
    let mut output = [0.0; 128];
    let operations = measure_memory_operations(|| {
        assert_eq!(consumer.render(&mut output), 0);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(observed.cursor().unwrap().consumed_frames, 128);
    producer.pump();
    let converted = observed.cursor().unwrap().consumed_frames;
    assert_eq!(converted, 128, "preparation must not advance playback");
    let mut pitched = [0.0; 64];
    assert_eq!(consumer.render(&mut pitched), 0);
    assert_eq!(observed.cursor().unwrap().consumed_frames, converted + 96);
    assert!(pitched.iter().all(|sample| sample.is_finite()));
    assert!(pitched.iter().any(|sample| sample.abs() > 0.1));
}

#[test]
fn stream_playback_cursor_holds_during_starvation_and_tracks_partial_blocks() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let (mut source, stream) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    let observed = stream.monitor();
    source.write_interleaved(&(1..=64).map(|n| n as f32).collect::<Vec<_>>());
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayStream {
                voice_id: VoiceId(1),
                stream,
                release: None,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    producer.pump();
    assert_eq!(observed.cursor().unwrap().consumed_frames, 0);
    let mut first = [0.0; 3];
    consumer.render(&mut first);
    assert_eq!(first, [1.0, 2.0, 3.0]);
    assert_eq!(observed.cursor().unwrap().consumed_frames, 3);
    let mut rest = [0.0; 21];
    assert_eq!(consumer.render(&mut rest), 8);
    assert_eq!(observed.cursor().unwrap().consumed_frames, 16);
    assert_eq!(consumer.clock.current_samples(), 24);
    assert_eq!(&rest[13..], &[0.0; 8]);
    producer.pump();
    assert_eq!(observed.cursor().unwrap().consumed_frames, 16);
    consumer.render(&mut first);
    assert_eq!(first, [17.0, 18.0, 19.0]);
    assert_eq!(observed.cursor().unwrap().consumed_frames, 19);
    source.flush();
    assert_eq!(observed.cursor().unwrap().consumed_frames, 0);
    consumer.render(&mut first);
    assert_eq!(
        observed.cursor().unwrap().consumed_frames,
        0,
        "old queued PCM cannot advance a new seek generation"
    );
}

#[test]
fn buffer_position_and_markers_follow_copied_pcm_even_when_a_rendered_block_is_late() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let monitor = VoiceMonitor::new(
        &[0.0, 12.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play(
        &sender,
        &control,
        vec![0.25; 32],
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.pump();
    consumer.clock.advance_rendered(8);
    let mut partial = [0.0; 3];
    consumer.render(&mut partial);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert_eq!(monitor.read().dsp_sample, 8);
    assert_eq!(monitor.position_seconds(), 11.0 / 48_000.0);
    assert_eq!(monitor.played_seconds(), 3.0 / 48_000.0);
    consumer.render(&mut [0.0; 13]);
    assert_eq!(monitor.position_seconds(), 16.0 / 48_000.0);
    assert_eq!(monitor.played_seconds(), 8.0 / 48_000.0);
    producer.pump();
    assert_eq!(monitor.poll_marker().unwrap().index, 1);
    assert!(
        monitor.poll_marker().is_none(),
        "the discarded initial marker must not fire"
    );
}

#[test]
fn stream_end_waits_until_its_last_pcm_is_consumed_and_recycled() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let (mut source, stream) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    let observed = stream.monitor();
    source.write_interleaved(&[0.25; 8]);
    source.finish();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayStream {
                voice_id: VoiceId(1),
                stream,
                release: None,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    producer.pump();
    assert!(observed.is_active());
    assert_eq!(observed.ended_generation(), None);
    consumer.render(&mut [0.0; 8]);
    producer.pump();
    assert!(!observed.is_active());
    assert_eq!(observed.cursor().unwrap().consumed_frames, 8);
    assert_eq!(observed.ended_generation(), Some(source.generation()));
}

#[test]
fn a_discarded_resampled_tail_still_retires_its_natural_stream_end() {
    for discard_tail in [false, true] {
        let (mut producer, mut consumer, sender, control) = bridge_with_callback(512, 480);
        let (mut source, stream) =
            acacia_audio_voice::voice::stream::streaming_voice_with_latency(48_000, 1, 500)
                .unwrap();
        let observed = stream.monitor();
        assert_eq!(source.write_interleaved(&vec![0.25; 12_384]), 12_384);
        source.prime();
        source.finish();
        sender
            .try_send(RuntimeAudioCommand {
                generation: control.current_generation(),
                command: AudioCommand::PlayStream {
                    voice_id: VoiceId(1),
                    stream,
                    release: None,
                    start: VoiceStart {
                        playback_rate: 1.25,
                        ..Default::default()
                    },
                },
            })
            .unwrap();
        producer.pump();
        for _ in 0..20 {
            consumer.render(&mut [0.0; 480]);
            producer.pump();
        }
        consumer.render(&mut [0.0; 128]);
        producer.pump();
        assert_eq!(observed.cursor().unwrap().consumed_frames, 12_160);
        assert!(observed.is_active());
        assert_eq!(observed.ended_generation(), None);
        if discard_tail {
            // A late device callback skips the queued final partial block.
            consumer.clock.advance_rendered(1024);
        }
        for _ in 0..4 {
            consumer.render(&mut [0.0; 480]);
            producer.pump();
        }
        assert!(!observed.is_active());
        assert_eq!(observed.ended_generation(), Some(source.generation()));
        assert_eq!(
            observed.cursor().unwrap().consumed_frames,
            if discard_tail { 12_160 } else { 12_384 },
            "discarded PCM must not advance the heard cursor"
        );
    }
}

#[test]
fn the_clock_estimates_output_latency_from_the_queued_blocks_and_the_device_buffer() {
    let (mut producer, mut consumer, _sender, _control) = bridge(256);
    let clock = Arc::clone(&producer.clock);
    assert_eq!(clock.output_latency_frames(), 0, "nothing runs yet");
    producer.pump();
    assert_eq!(
        clock.output_latency_frames(),
        768,
        "two blocks ahead of a 256-frame callback"
    );
    consumer.render(&mut [0.0; 512]);
    producer.pump();
    assert_eq!(
        clock.output_latency_frames(),
        1024,
        "blocks stay at 256 frames while the device asks for 512"
    );
    assert_eq!(clock.output_latency_seconds(), 1024.0 / 48_000.0);
    drop(producer);
    assert_eq!(
        clock.output_latency_frames(),
        0,
        "the estimate leaves with the stream"
    );
}
