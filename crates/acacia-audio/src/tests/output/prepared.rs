use super::*;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::{limits::RenderLimits, reclaim::reclaim_channel};
use crate::test_allocation::{measure_memory_operations, MemoryOperations};
use crate::transport::{runtime_channel, RuntimeSender};
use crate::{AudioCommand, PlaybackState, VoiceId, VoiceMonitor, VoiceSource, VoiceStart};

fn bridge(
    frames: usize,
) -> (
    RenderProducer,
    PreparedConsumer,
    RuntimeSender,
    AudioRuntimeControl,
) {
    let config = AudioConfig {
        buffer_size: frames as u32,
        physical_voices: 2,
        ..Default::default()
    };
    let (sender, receiver) = runtime_channel(32);
    let (reclaim_tx, reclaim_rx) = reclaim_channel(2);
    let control = AudioRuntimeControl::new();
    control.begin_generation();
    let mut mixer = MixerEngine::new_realtime(&config, AudioDiagnostics::default(), reclaim_tx);
    mixer.prepare_render(RenderLimits::new(frames, 1), config.sample_rate);
    let (producer, consumer, _) = RenderProducer::new(
        mixer,
        receiver,
        reclaim_rx,
        control.clone(),
        &config,
        frames,
        1,
    );
    (producer, consumer, sender, control)
}

fn play(
    sender: &RuntimeSender,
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
    let monitor = VoiceMonitor::new(&[0.0, 4.0 / 24_000.0], 24_000, 0.0, 0.0);
    play(
        &sender,
        &control,
        vec![0.25; 16],
        24_000,
        VoiceStart {
            pitch: 2.0,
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
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
    );
    assert_eq!(output, [0.25; 8]);
    producer.pump();
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 0);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 4);
    consumer.render(&mut output);
    assert!(!monitor.read().state.is_terminal());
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
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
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
fn streaming_pitch_changes_consume_source_only_on_the_producer() {
    let (mut producer, mut consumer, sender, control) = bridge(64);
    let (mut source, stream) = crate::streaming_voice(48_000, 1).unwrap();
    let observed = stream.clone();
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
    assert_eq!(before, 128);
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::SetVoicePitch {
                voice_id: VoiceId(1),
                pitch: 1.5,
            },
        })
        .unwrap();
    let mut output = [0.0; 128];
    let operations = measure_memory_operations(|| {
        assert_eq!(consumer.render(&mut output), 0);
    });
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
    );
    assert_eq!(observed.cursor().unwrap().consumed_frames, before);
    producer.pump();
    let converted = observed.cursor().unwrap().consumed_frames;
    assert!(
        converted > before + 64,
        "pitch conversion must run during preparation"
    );
    let mut pitched = [0.0; 64];
    assert_eq!(consumer.render(&mut pitched), 0);
    assert_eq!(observed.cursor().unwrap().consumed_frames, converted);
    assert!(pitched.iter().all(|sample| sample.is_finite()));
    assert!(pitched.iter().any(|sample| sample.abs() > 0.1));
}
