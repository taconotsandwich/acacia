use super::*;
use crate::output::prepared::tests::{bridge, play};
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_voice::{voice::monitor::AudioVoiceMonitor, voice::source::VoiceSource};

#[test]
fn manual_calls_render_exactly_the_requested_frames_before_applying_the_next_control() {
    let (producer, consumer, sender, control) = bridge(8);
    play(&sender, &control, vec![0.5; 512], 48_000, VoiceStart::default());
    let mut renderer = ManualRenderer { producer, consumer };
    renderer.render_into(&mut []);
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 0);
    let mut first = [0.0; 3];
    renderer.render_into(&mut first);
    assert_eq!(first, [0.5; 3]);
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 3);
    assert_eq!(renderer.consumer.clock.current_samples(), 3);
    assert_eq!(renderer.consumer.clock.output_latency_frames(), 0);
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::SetMasterVolume { volume: 0.5 },
        })
        .unwrap();
    let mut next = [0.0; 257];
    renderer.render_into(&mut next);
    assert_eq!(next, [0.25; 257]);
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 260);
    assert_eq!(renderer.consumer.clock.current_samples(), 260);
}

#[test]
fn manual_consumption_preserves_prepared_pcm_and_returns_the_same_mixer_to_realtime() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let monitor = AudioVoiceMonitor::default();
    play(
        &sender,
        &control,
        (0..64).map(|frame| frame as f32).collect(),
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.pump();
    consumer.render(&mut [0.0; 3]);
    let mut renderer = ManualRenderer { producer, consumer };
    let mut middle = [0.0; 10];
    renderer.render_into(&mut middle);
    assert_eq!(middle, std::array::from_fn(|frame| (frame + 3) as f32));
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 16);
    let mut tail = [0.0; 7];
    renderer.render_into(&mut tail);
    assert_eq!(tail, std::array::from_fn(|frame| (frame + 13) as f32));
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 20);
    assert_eq!(monitor.position_seconds(), 20.0 / 48_000.0);
    let ManualRenderer {
        mut producer,
        mut consumer,
    } = renderer;
    producer.pump();
    let mut resumed = [0.0; 8];
    assert_eq!(consumer.render(&mut resumed), 0);
    assert_eq!(resumed, std::array::from_fn(|frame| (frame + 20) as f32));
    assert_eq!(consumer.clock.current_samples(), 28);
}

#[test]
fn paused_manual_calls_keep_prepared_pcm_and_clock_until_resume() {
    let (mut producer, consumer, sender, control) = bridge(8);
    play(
        &sender,
        &control,
        (0..64).map(|frame| frame as f32).collect(),
        48_000,
        VoiceStart::default(),
    );
    producer.pump();
    let mut renderer = ManualRenderer { producer, consumer };
    renderer.render_into(&mut [0.0; 3]);
    renderer.consumer.clock.set_paused(true);
    let mut output = [1.0; 17];
    renderer.render_into(&mut output);
    assert_eq!(output, [0.0; 17]);
    assert_eq!(renderer.consumer.clock.current_samples(), 3);
    renderer.consumer.clock.set_paused(false);
    renderer.render_into(&mut output);
    assert_eq!(output, std::array::from_fn(|frame| (frame + 3) as f32));
    assert_eq!(renderer.consumer.clock.current_samples(), 20);
}

#[test]
fn a_new_generation_discards_queued_pcm_without_advancing_the_manual_clock() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    play(&sender, &control, vec![0.5; 32], 48_000, VoiceStart::default());
    producer.pump();
    consumer.render(&mut [0.0; 3]);
    control.begin_generation();
    play(&sender, &control, vec![0.25; 32], 48_000, VoiceStart::default());
    let mut renderer = ManualRenderer { producer, consumer };
    let mut output = [0.0; 17];
    renderer.render_into(&mut output);
    assert_eq!(output, [0.25; 17]);
    assert_eq!(renderer.consumer.clock.current_samples(), 20);
    assert_eq!(renderer.producer.mixer.clock.current_samples(), 20);
}

#[test]
fn manual_completion_and_markers_are_published_before_the_call_returns() {
    let (producer, consumer, sender, control) = bridge(8);
    let monitor = AudioVoiceMonitor::new(
        &[2.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play(
        &sender,
        &control,
        vec![0.5; 11],
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    let mut renderer = ManualRenderer { producer, consumer };
    renderer.render_into(&mut [0.0; 3]);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert_eq!(monitor.read_marker().unwrap().dsp_sample, 2);
    renderer.render_into(&mut [0.0; 8]);
    assert_eq!(monitor.read().state, AudioRenderState::Finished);
    assert_eq!(monitor.position_seconds(), 11.0 / 48_000.0);
}

#[test]
fn manual_drain_resets_generation_and_reclaims_stale_commands() {
    let (mut producer, consumer, sender, control) = bridge(8);
    let clip_data: Arc<[f32]> = Arc::from([0.25]);
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: AudioVoiceId::from_raw(41),
                source: VoiceSource::Buffer,
                clip_data: clip_data.clone(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    control.begin_generation();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::SetSpeedOfSound { speed: 123.0 },
        })
        .unwrap();
    producer.mixer.master_volume = 0.25;
    let mut renderer = ManualRenderer { producer, consumer };
    renderer.drain();
    assert_eq!(renderer.producer.mixer.master_volume, 1.0);
    assert_eq!(renderer.producer.mixer.speed_of_sound, 123.0);
    assert!(renderer.producer.mixer.active_voices.is_empty());
    assert_eq!(Arc::strong_count(&clip_data), 1);
}

#[test]
fn refused_delivery_storage_preserves_pcm_and_manual_clock_until_retry() {
    let (mut producer, mut consumer, sender, control) = bridge(64);
    let monitor = AudioVoiceMonitor::default();
    play(
        &sender,
        &control,
        vec![0.5; 512],
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.drain_manual_commands();
    let retained = control.memory.usage(None).reserved_bytes;
    control.memory.set_limit(None, retained).unwrap();
    let mut output = [1.0; 64];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            producer.render_manual(&mut consumer, &mut output),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(output, [0.0; 64]);
    assert_eq!(consumer.clock.current_samples(), 0);
    assert_eq!(producer.mixer.clock.current_samples(), 0);
    assert_eq!(
        producer
            .mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        0
    );
    assert_eq!(monitor.position_seconds(), 0.0);
    assert_eq!(control.memory.usage(None).reserved_bytes, retained);
    control.memory.set_limit(None, u64::MAX).unwrap();
    producer.render_manual(&mut consumer, &mut output).unwrap();
    assert_eq!(output, [0.5; 64]);
    assert_eq!(consumer.clock.current_samples(), 64);
    assert_eq!(monitor.position_seconds(), 64.0 / 48_000.0);
}

#[test]
fn delivery_admission_covers_maximum_rate_stretched_loop_boundaries() {
    let (mut producer, mut consumer, sender, control) = bridge(37);
    let monitor = AudioVoiceMonitor::default();
    let stretch = acacia_audio_voice::voice::time_stretch::PreparedTimeStretch::new(
        acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
            .with_tempo(4.0)
            .with_transpose_semitones(24.0)
            .with_quality(acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality::LowLatency),
        1,
        192_000,
        &control.memory,
    )
    .unwrap();
    play(
        &sender,
        &control,
        vec![0.5; 3],
        192_000,
        VoiceStart {
            time_stretch: Some(stretch),
            monitor: Some(monitor.clone()),
            looping: true,
            loop_region: Some(0..3),
            playback_rate: 4.0,
            ..Default::default()
        },
    );
    let mut output = [0.0; 37];
    for _ in 0..8 {
        producer.render_manual(&mut consumer, &mut output).unwrap();
        assert!(output.iter().all(|sample| sample.is_finite()));
    }
    let retained = control.memory.usage(None).reserved_bytes;
    control.memory.set_limit(None, retained).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for _ in 0..8 {
            producer.render_manual(&mut consumer, &mut output).unwrap();
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(consumer.clock.current_samples(), 16 * 37);
    assert!(monitor.position_seconds() * 192_000.0 < 3.0);
    assert_eq!(control.memory.usage(None).reserved_bytes, retained);
}

#[test]
fn stop_reuses_consumed_delivery_storage_without_budget_headroom() {
    let (mut producer, mut consumer, sender, control) = bridge(8);
    let monitor = AudioVoiceMonitor::default();
    play(
        &sender,
        &control,
        vec![0.5; 512],
        48_000,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    );
    producer.pump();
    consumer.render(&mut [0.0; 16]);
    let retained = control.memory.usage(None).reserved_bytes;
    control.memory.set_limit(None, retained).unwrap();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::StopVoiceAt {
                voice_id: AudioVoiceId::from_raw(1),
                at: 0.into(),
                fade: acacia_audio_clock::AudioFade::IMMEDIATE,
            },
        })
        .unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        producer.pump();
    });
    assert_eq!(operations.allocations, 0);
    assert!(producer.pending_command.is_none());
    assert!(producer.mixer.active_voices.is_empty());
    consumer.render(&mut [0.0; 1]);
    assert_eq!(monitor.read().state, AudioRenderState::Stopped);
    assert!(control.memory.usage(None).reserved_bytes <= retained);
}
