use super::*;
#[cfg(test)]
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;
use acacia_audio_mixer::voice::stream::StreamingVoiceProducerInternal;
use acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_mixer::{
    voice::monitor::VoiceMonitor, voice::time_stretch::TimeStretchOptions,
    voice::time_stretch::TimeStretchQuality,
};

#[path = "time_stretch_cost.rs"]
mod cost;

#[path = "time_stretch_partition.rs"]
mod partition;

fn options(tempo: f32, transpose: f32) -> TimeStretchOptions {
    TimeStretchOptions {
        tempo,
        transpose_semitones: transpose,
        quality: TimeStretchQuality::LowLatency,
    }
}

fn tone(frames: usize, hz: f32) -> Arc<[f32]> {
    (0..frames)
        .map(|frame| (std::f32::consts::TAU * hz * frame as f32 / 48_000.0).sin() * 0.5)
        .collect::<Vec<_>>()
        .into()
}

fn start(options: TimeStretchOptions, monitor: &VoiceMonitor) -> VoiceStart {
    VoiceStart {
        time_stretch: Some(
            PreparedTimeStretch::new(
                options,
                1,
                48_000,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ),
        monitor: Some(monitor.clone()),
        ..Default::default()
    }
}

#[test]
fn tempo_changes_duration_and_transposition_changes_pitch_in_the_mixer() {
    for (tempo, transpose, playback) in [(0.5, 12.0, 1.0), (1.5, -12.0, 1.0), (1.0, 7.0, 1.5)] {
        let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
        let monitor = VoiceMonitor::new(
            &[0.0, 0.1],
            48_000,
            0.0,
            0.0,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut start = start(options(tempo, transpose), &monitor);
        start.playback_rate = playback;
        let clip = tone(12_000, 440.0);
        play_ramp(&mut engine, &clip, start);
        let expected = (12_000.0 / f64::from(tempo * playback)).ceil() as usize;
        let mut output = vec![0.0; expected + 64];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                let frames = output.len();
                engine.render(&mut output, frames, 1, 48_000);
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        assert_eq!(
            monitor.read().state,
            acacia_audio_mixer::voice::monitor::PlaybackState::Finished
        );
        assert!((monitor.position_seconds() - 0.25).abs() < 1e-8);
        assert!(output[expected + 1..].iter().all(|value| *value == 0.0));
        assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 0);
        let marker = monitor.poll_marker().unwrap();
        assert!((marker.dsp_sample as f64 - 4_800.0 / f64::from(tempo * playback)).abs() <= 1.0);
        let clean = &output[1000..expected - 100];
        let crossings = clean
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        let hz = crossings as f64 * 48_000.0 / clean.len() as f64;
        let expected_hz = 440.0 * 2.0_f64.powf(f64::from(transpose) / 12.0) * f64::from(playback);
        assert!(
            (hz / expected_hz - 1.0).abs() < 0.04,
            "{hz} / {expected_hz}"
        );
    }
}

#[test]
fn loop_markers_follow_emitted_source_time_instead_of_fft_lookahead() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[0.0, 1000.0 / 48_000.0, 1500.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut start = start(options(1.25, 7.0), &monitor);
    start.looping = true;
    start.loop_region = Some(1000..2000);
    play_ramp(&mut engine, &tone(3000, 440.0), start);
    render_mono(&mut engine, 3201);
    let markers: Vec<_> = std::iter::from_fn(|| monitor.poll_marker())
        .map(|marker| (marker.index, marker.dsp_sample))
        .collect();
    assert_eq!(
        markers,
        [
            (0, 0),
            (1, 800),
            (2, 1200),
            (1, 1600),
            (2, 2000),
            (1, 2400),
            (2, 2800),
            (1, 3200)
        ]
    );
    assert!((monitor.position_seconds() * 48_000.0 - 1001.25).abs() < 1e-6);
}

#[test]
fn seek_discards_processed_lookahead_and_rearms_source_markers() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[0.0, 10_000.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut engine,
        &tone(48_000, 440.0),
        start(options(0.5, 0.0), &monitor),
    );
    render_mono(&mut engine, 256);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 0);
    seek(&mut engine, 10_000);
    let output = render_mono(&mut engine, 512);
    assert_eq!(output[95], 0.0);
    assert_eq!(
        monitor.poll_marker(),
        Some(acacia_audio_mixer::voice::monitor::VoiceMarker {
            index: 1,
            dsp_sample: 352
        })
    );
    assert!((monitor.position_seconds() * 48_000.0 - 10_208.0).abs() < 1e-6);
}

#[test]
fn pcm_stream_cursor_tracks_playback_while_the_processor_reads_ahead() {
    let clip = tone(4000, 440.0);
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (mut producer, consumer) = streaming_voice(48_000, 1).unwrap();
    let feed = consumer.monitor();
    producer.write_interleaved(&clip);
    producer.finish();
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: VoiceId(1),
            stream: consumer,
            release: None,
            start: start(options(0.5, 12.0), &monitor),
        })
        .unwrap();
    let first = render_mono(&mut engine, 64);
    assert_eq!(feed.cursor().unwrap().consumed_frames, 32);
    assert!(feed.buffered_frames() < 4000 - 32);
    let mut reference = MixerEngine::new_from_config(&AudioConfig::default());
    play_ramp(
        &mut reference,
        &clip,
        start(options(0.5, 12.0), &VoiceMonitor::default()),
    );
    assert_eq!(first, render_mono(&mut reference, 64));
    assert_eq!(
        render_mono(&mut engine, 8000),
        render_mono(&mut reference, 8000)
    );
    assert_eq!(feed.cursor().unwrap().consumed_frames, 4000);
    assert_eq!(feed.ended_generation(), Some(producer.generation()));
}

#[test]
fn a_stream_flush_discards_old_processed_pcm_and_publishes_the_new_generation() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (mut producer, consumer) = streaming_voice(48_000, 1).unwrap();
    let feed = consumer.monitor();
    producer.write_interleaved(&tone(4000, 220.0));
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: VoiceId(1),
            stream: consumer,
            release: None,
            start: start(options(0.5, 0.0), &VoiceMonitor::default()),
        })
        .unwrap();
    render_mono(&mut engine, 128);
    let generation = producer.flush();
    let clip = tone(4000, 880.0);
    producer.write_interleaved(&clip);
    producer.finish();
    let mut reference = MixerEngine::new_from_config(&AudioConfig::default());
    play_ramp(
        &mut reference,
        &clip,
        start(options(0.5, 0.0), &VoiceMonitor::default()),
    );
    assert_eq!(
        render_mono(&mut engine, 512),
        render_mono(&mut reference, 512)
    );
    assert_eq!(feed.cursor().unwrap().generation, generation);
    assert_eq!(feed.cursor().unwrap().consumed_frames, 256);
}

#[test]
fn live_rates_reuse_analysis_without_allocating_or_rewinding() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut engine,
        &tone(48_000, 440.0),
        start(options(0.7, 0.0), &monitor),
    );
    render_mono(&mut engine, 256);
    let mut output = [0.0; 64];
    let mut previous = monitor.position_seconds();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for index in 0..100 {
            engine
                .apply_command(AudioCommand::SetVoiceTimeStretch {
                    voice_id: VoiceId(1),
                    options: options(if index % 2 == 0 { 0.7 } else { 1.3 }, (index % 12) as f32),
                    prepared: None,
                })
                .unwrap();
            engine.render(&mut output, 64, 1, 48_000);
            engine.advance_clock(64);
            let position = monitor.position_seconds();
            assert!(position > previous);
            previous = position;
            assert!(output.iter().all(|value| value.is_finite()));
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn device_delivery_publishes_only_consumed_processed_audio() {
    use acacia_audio_mixer::voice::monitor::delivery::DeliveryQueue;
    use acacia_audio_mixer::voice::monitor::delivery::batch::PlaybackBatch;
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let delivery = DeliveryQueue::default();
    engine.defer_publications(delivery.clone());
    let monitor = VoiceMonitor::new(
        &[0.0, 80.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (mut producer, consumer) = streaming_voice(48_000, 1).unwrap();
    let feed = consumer.monitor();
    producer.write_interleaved(&tone(4000, 440.0));
    producer.finish();
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: VoiceId(1),
            stream: consumer,
            release: None,
            start: start(options(1.25, 12.0), &monitor),
        })
        .unwrap();
    engine.prepare_delivery_render(128).unwrap();
    render_mono(&mut engine, 128);
    assert_eq!(feed.cursor().unwrap().consumed_frames, 0);
    assert_eq!(monitor.position_seconds(), 0.0);
    assert!(monitor.poll_marker().is_none());
    let mut batch = PlaybackBatch::default();
    delivery.take(&mut batch);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        batch.consume(0, 64)
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(feed.cursor().unwrap().consumed_frames, 80);
    assert!((monitor.position_seconds() * 48_000.0 - 80.0).abs() < 1e-8);
    batch.consume(64, 128);
    batch.finish();
    assert_eq!(feed.cursor().unwrap().consumed_frames, 160);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 0);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 64);
}

#[test]
fn replacing_a_processed_stream_retires_its_routes_and_rebases_its_timeline() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[2_000.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let old = play_stream(
        &mut engine,
        &tone(4800, 440.0),
        start(options(0.5, 7.0), &monitor),
    );
    render_mono(&mut engine, 256);
    let (mut next, stream) = ring(&tone(2000, 880.0));
    let feed = stream.monitor();
    next.finish();
    replace(&mut engine, stream, None, 0, None, 2_000.0 / 48_000.0);
    let mut output = [0.0; 512];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.render(&mut output, 512, 1, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(output[95], 0.0);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 352);
    assert!((monitor.position_seconds() * 48_000.0 - 2_208.0).abs() < 1e-6);
    assert_eq!(feed.cursor().unwrap().consumed_frames, 208);
    assert_eq!(engine.drain_reclaims(), 2);
    assert!(old.consumer_released());
}

#[test]
fn key_off_drains_processed_loop_audio_before_its_stream_release() {
    let clip = tone(3000, 440.0);
    let (mut body, stream) = ring(&looped_body(&clip, 1000..2000, 5));
    body.finish();
    let (mut tail, release) = ring(&clip[2000..]);
    tail.finish();
    let public_tail = release.monitor();
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[2000.0 / 48_000.0],
        48_000,
        1000.0 / 48_000.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut start = start(options(0.5, 7.0), &monitor);
    start.looping = true;
    start.start_frame = 1000;
    start.loop_region = Some(1000..2000);
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: VoiceId(1),
            stream,
            release: Some(release),
            start,
        })
        .unwrap();
    render_mono(&mut engine, 64);
    assert_eq!(public_tail.cursor().unwrap().consumed_frames, 0);
    engine
        .apply_command(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    render_mono(&mut engine, 10_000);
    assert_eq!(
        monitor.read().state,
        acacia_audio_mixer::voice::monitor::PlaybackState::Finished
    );
    assert!((monitor.position_seconds() * 48_000.0 - 3000.0).abs() < 1e-6);
    assert_eq!(public_tail.cursor().unwrap().consumed_frames, 1000);
    assert!(monitor.poll_marker().unwrap().dsp_sample >= 2000);
}

#[test]
fn enabling_a_buffered_loop_after_prefetch_reached_eof_keeps_the_voice_alive() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = VoiceMonitor::new(
        &[0.0, 250.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut engine,
        &tone(500, 440.0),
        start(options(0.5, 0.0), &monitor),
    );
    render_mono(&mut engine, 64);
    set_loop(&mut engine, true, Some(0..500));
    render_mono(&mut engine, 2000);
    assert_eq!(
        monitor.read().state,
        acacia_audio_mixer::voice::monitor::PlaybackState::Playing
    );
    assert!((monitor.position_seconds() * 48_000.0 - 32.0).abs() < 1e-6);
    let markers: Vec<_> = std::iter::from_fn(|| monitor.poll_marker())
        .map(|marker| (marker.index, marker.dsp_sample))
        .collect();
    assert_eq!(markers, [(0, 0), (1, 500), (0, 1000), (1, 1500), (0, 2000)]);
}
