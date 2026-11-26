use super::*;
use crate::output::prepared::RenderProducer;
use crate::runtime_control::AudioRuntimeControl;
use acacia_audio_clock::DspClock;
use acacia_audio_core::VoiceId;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart, config::AudioConfig};
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use acacia_audio_voice::{voice::monitor::VoiceMonitor, voice::source::VoiceSource};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

#[test]
fn speaker_layouts_route_reordered_channels_and_fold_surround_on_device_conversion() {
    use acacia_audio_core::{ChannelMixMatrix, Speaker, SpeakerLayout};
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let mut discrete = vec![0.0; 64];
    discrete[0] = 0.1;
    discrete[1] = 0.2;
    discrete[63] = 0.9;
    for (layout, gains, expected) in [
        (
            SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
            vec![0.2, 0.1],
            [0.1, 0.2],
        ),
        (
            SpeakerLayout::surround_5_1(),
            vec![0.1, 0.2, 0.05, 0.8, 0.03, 0.07],
            [0.1 + 0.08 * half, 0.2 + 0.12 * half],
        ),
        (
            SpeakerLayout::surround_7_1_4(),
            vec![0.0, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3],
            [0.0, 0.15],
        ),
        (SpeakerLayout::discrete(64).unwrap(), discrete, [0.1, 0.2]),
    ] {
        for device_rate in [48_000, 44_100] {
            let config = AudioConfig {
                mix_layout: Some(layout.clone()),
                buffer_size: 128,
                physical_voices: 1,
                virtual_voices: 1,
                ..Default::default()
            };
            let (sender, receiver) = acacia_audio_clock::transport::runtime_channel(8);
            let control = AudioRuntimeControl::new(Default::default());
            let (reclaim_tx, reclaim_rx) =
                acacia_audio_mixer::mixer::reclaim::reclaim_channel(1, &control.memory).unwrap();
            let generation = control.begin_generation();
            let mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_realtime(
                &config,
                AudioDiagnostics::default(),
                reclaim_tx,
                &control.memory,
            )
            .unwrap();
            let (mut producer, mut consumer, clock) = RenderProducer::new(
                mixer,
                receiver,
                reclaim_rx,
                control,
                config.buffer_size as usize,
                128,
                layout.channels(),
            )
            .unwrap();
            producer.activate();
            assert_eq!(**consumer.mix_layout, layout);
            sender
                .try_send(RuntimeAudioCommand {
                    generation,
                    command: AudioCommand::PlayVoice {
                        voice_id: VoiceId(1),
                        source: VoiceSource::Buffer,
                        clip_data: vec![1.0; 8192].into(),
                        clip_sample_rate: 48_000,
                        clip_channels: 1,
                        start: VoiceStart {
                            mix_matrix: Some(
                                acacia_audio_core::PreparedMixMatrix::new(
                                    ChannelMixMatrix::new(
                                        1,
                                        layout.channels() as u16,
                                        gains.clone(),
                                    )
                                    .unwrap(),
                                    &acacia_audio_core::AudioMemory::default(),
                                )
                                .unwrap(),
                            ),
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
            producer.prepare_callback(&mut consumer, 4096).unwrap();
            let source = AudioPcmFormat {
                sample_rate: 48_000,
                channels: layout.channels() as u16,
            };
            let mut adapter = FormatAdapter::new(
                source,
                AudioPcmFormat {
                    sample_rate: device_rate,
                    channels: 2,
                },
                &layout,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            let mut cursor =
                OutputCursor::new(source.channels, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            let mut output = [0.0; 600];
            let memory = measure_memory_operations(|| {
                assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0);
            });
            assert_eq!((memory.allocations, memory.deallocations), (0, 0));
            for frame in output.as_chunks::<2>().0 {
                for (sample, expected) in frame.iter().zip(expected) {
                    assert!(
                        (*sample - expected).abs() < 1e-5,
                        "{layout:?}, rate {device_rate}: {frame:?} != {expected}"
                    );
                }
            }
            assert_eq!(
                clock.current_samples(),
                (300.0 * 48_000.0 / device_rate as f64) as u64
            );
        }
    }
}

fn bridge(
    rate: u32,
    channels: u16,
    frequency: f64,
) -> (
    RenderProducer,
    PreparedConsumer,
    Arc<DspClock>,
    VoiceMonitor,
    AudioRuntimeControl,
) {
    let config = AudioConfig {
        sample_rate: rate,
        buffer_size: 128,
        physical_voices: 2,
        ..Default::default()
    };
    let (sender, receiver) = acacia_audio_clock::transport::runtime_channel(32);
    let control = AudioRuntimeControl::new(Default::default());
    let (reclaim_tx, reclaim_rx) =
        acacia_audio_mixer::mixer::reclaim::reclaim_channel(2, &control.memory).unwrap();
    let generation = control.begin_generation();
    let mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_realtime(
        &config,
        AudioDiagnostics::default(),
        reclaim_tx,
        &control.memory,
    )
    .unwrap();
    let (mut producer, mut consumer, clock) = RenderProducer::new(
        mixer,
        receiver,
        reclaim_rx,
        control.clone(),
        config.buffer_size as usize,
        128,
        channels as usize,
    )
    .unwrap();
    producer.activate();
    let monitor = VoiceMonitor::new(
        &[500.0 / rate as f32],
        rate,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    sender
        .try_send(RuntimeAudioCommand {
            generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: (0..32_768)
                    .map(|frame| {
                        (std::f64::consts::TAU * frequency * frame as f64 / rate as f64).sin()
                            as f32
                    })
                    .collect(),
                clip_sample_rate: rate,
                clip_channels: 1,
                start: VoiceStart {
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        })
        .unwrap();
    producer.prepare_callback(&mut consumer, 4096).unwrap();
    (producer, consumer, clock, monitor, control)
}

#[test]
fn rate_conversion_preserves_frequency_clock_and_publications_without_callback_allocation() {
    for (source_rate, device_rate) in [
        (48_000, 44_100),
        (44_100, 48_000),
        (48_000, 96_000),
        (96_000, 16_000),
    ] {
        let (mut producer, mut consumer, clock, monitor, _) = bridge(source_rate, 1, 1000.0);
        let source = AudioPcmFormat {
            sample_rate: source_rate,
            channels: 1,
        };
        let mut adapter = FormatAdapter::new(
            source,
            AudioPcmFormat {
                sample_rate: device_rate,
                channels: 2,
            },
            &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut cursor = OutputCursor::new(1, &acacia_audio_core::AudioMemory::default()).unwrap();
        let mut output = [0.0; 254];
        let mut error = 0.0_f64;
        let mut count = 0;
        for block in 0..12 {
            producer.pump();
            let operations = measure_memory_operations(|| {
                assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0)
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            let consumed = ((block + 1) * 127 * source_rate as usize / device_rate as usize) as u64;
            assert_eq!(clock.current_samples(), consumed);
            assert!((monitor.played_seconds() - consumed as f64 / source_rate as f64).abs() < 1e-9);
            if consumed <= 500 {
                assert!(
                    monitor.poll_marker().is_none(),
                    "lookahead published a marker early"
                );
            }
            for (frame, pair) in output.as_chunks::<2>().0.iter().enumerate() {
                assert_eq!(pair[0], pair[1]);
                if block == 0 {
                    continue;
                }
                let expected = (std::f64::consts::TAU * 1000.0 * (block * 127 + frame) as f64
                    / device_rate as f64)
                    .sin();
                error += (pair[0] as f64 - expected).powi(2);
                count += 1;
            }
        }
        assert!(
            (error / count as f64).sqrt() < 0.005,
            "{source_rate} -> {device_rate}: {error}/{count}"
        );
    }
}

#[test]
fn device_changes_retain_fractional_phase_history_and_paused_position() {
    let (mut producer, mut consumer, clock, _, control) = bridge(48_000, 1, 1000.0);
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let mut cursor = OutputCursor::new(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut expected_position = 0.0;
    for rate in [44_100, 48_000, 96_000, 16_000, 44_100] {
        let mut adapter = FormatAdapter::new(
            source,
            AudioPcmFormat {
                sample_rate: rate,
                channels: 1,
            },
            &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut output = [0.0; 137];
        producer.prepare_callback(&mut consumer, 4096).unwrap();
        clock.set_paused(true);
        let before = clock.current_samples();
        let phase = cursor.phase;
        assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0);
        assert_eq!(output, [0.0; 137]);
        assert_eq!(clock.current_samples(), before);
        assert_eq!(cursor.phase, phase);
        clock.set_paused(false);
        assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0);
        for (frame, sample) in output.iter().enumerate().skip(64) {
            let at = expected_position + frame as f64 * 48_000.0 / rate as f64;
            let expected = (std::f64::consts::TAU * 1000.0 * at / 48_000.0).sin();
            assert!(
                (*sample as f64 - expected).abs() < 0.005,
                "rate {rate}, frame {frame}: {sample} != {expected}"
            );
        }
        expected_position += 137.0 * 48_000.0 / rate as f64;
        assert!((clock.current_samples() as f64 + cursor.phase - expected_position).abs() < 1e-9);
    }
    control.begin_generation();
    let mut adapter = FormatAdapter::new(
        source,
        source,
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut output = [1.0; 8];
    adapter.render(&mut consumer, &mut cursor, &mut output);
    assert_eq!(output, [0.0; 8]);
    assert_eq!(cursor.phase, 0.0);
}

#[test]
fn manual_frames_preserve_fractional_device_phase_and_advance_filter_history() {
    let (mut producer, mut consumer, clock, _, _) = bridge(48_000, 1, 1000.0);
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let mut adapter = FormatAdapter::new(
        source,
        AudioPcmFormat {
            sample_rate: 44_100,
            channels: 1,
        },
        &acacia_audio_core::SpeakerLayout::mono(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut cursor = OutputCursor::new(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    adapter.render(&mut consumer, &mut cursor, &mut [0.0; 137]);
    let phase = cursor.phase;
    assert!(phase > 0.01 && phase < 0.99);
    let mut manual = [0.0; 79];
    let before = clock.current_samples();
    producer.render_manual(&mut consumer, &mut manual).unwrap();
    cursor.advance_manual(&manual, manual.len(), 1, consumer.generation());
    assert_eq!(clock.current_samples(), before + 79);
    assert_eq!(cursor.phase, phase);
    let resumed_at = clock.current_samples() as f64 + phase;
    producer.pump();
    let mut resumed = [0.0; 137];
    assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut resumed), 0);
    for (frame, sample) in resumed.iter().enumerate() {
        let position = resumed_at + frame as f64 * 48_000.0 / 44_100.0;
        let expected = (std::f64::consts::TAU * 1000.0 * position / 48_000.0).sin();
        assert!(
            (*sample as f64 - expected).abs() < 0.005,
            "frame {frame}: {sample} != {expected}"
        );
    }
}

#[test]
fn downsampling_filters_aliases_and_handles_more_than_eight_mixer_channels() {
    let (mut producer, mut consumer, _, _, _) = bridge(48_000, 12, 12_000.0);
    let mut cursor = OutputCursor::new(12, &acacia_audio_core::AudioMemory::default()).unwrap();
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 12,
    };
    let mut adapter = FormatAdapter::new(
        source,
        AudioPcmFormat {
            sample_rate: 16_000,
            channels: 1,
        },
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut output = [0.0; 512];
    assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0);
    producer.pump();
    let operations = measure_memory_operations(|| {
        assert_eq!(adapter.render(&mut consumer, &mut cursor, &mut output), 0)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().all(|sample| sample.abs() < 0.001));
}

#[test]
fn starved_conversion_inserts_silence_and_continues_on_the_device_timeline() {
    let (mut producer, mut consumer, clock, _, _) = bridge(48_000, 1, 1000.0);
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let mut adapter = FormatAdapter::new(
        source,
        AudioPcmFormat {
            sample_rate: 16_000,
            channels: 2,
        },
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut cursor = OutputCursor::new(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut output = [0.0; 8192];
    assert!(adapter.render(&mut consumer, &mut cursor, &mut output) > 0);
    assert_eq!(clock.current_samples(), 12_288);
    assert!(output[7000..].iter().all(|sample| *sample == 0.0));
    producer.prepare_callback(&mut consumer, 4096).unwrap();
    assert_eq!(
        adapter.render(&mut consumer, &mut cursor, &mut output[..512]),
        0
    );
    assert_eq!(clock.current_samples(), 13_056);
    assert!(output[..512].iter().any(|sample| sample.abs() > 0.5));
}

#[test]
fn different_callback_partitions_produce_the_same_pcm_and_playback_position() {
    let (_whole_producer, mut whole, whole_clock, _, _) = bridge(48_000, 2, 1000.0);
    let (_split_producer, mut split, split_clock, _, _) = bridge(48_000, 2, 1000.0);
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let destination = AudioPcmFormat {
        sample_rate: 44_100,
        channels: 6,
    };
    let mut first = FormatAdapter::new(
        source,
        destination,
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut second = FormatAdapter::new(
        source,
        destination,
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut first_cursor =
        OutputCursor::new(2, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut second_cursor =
        OutputCursor::new(2, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut expected = [0.0; 3600];
    let mut actual = [0.0; 3600];
    first.render(&mut whole, &mut first_cursor, &mut expected);
    let mut start = 0;
    for frames in [1, 127, 2, 211, 3, 256] {
        second.render(
            &mut split,
            &mut second_cursor,
            &mut actual[start * 6..(start + frames) * 6],
        );
        start += frames;
    }
    for (expected, actual) in expected.iter().zip(actual) {
        assert!((*expected - actual).abs() < 1e-6);
    }
    assert_eq!(whole_clock.current_samples(), split_clock.current_samples());
    assert!((first_cursor.phase - second_cursor.phase).abs() < 1e-9);
    assert!(
        actual
            .as_chunks::<6>()
            .0
            .iter()
            .all(|frame| frame[2..] == [0.0; 4])
    );
}

#[test]
fn output_latency_counts_device_time_in_mixer_frames_without_double_counting_lookahead() {
    let (mut producer, mut consumer, clock, _, _) = bridge(48_000, 1, 1000.0);
    let source = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let mut adapter = FormatAdapter::new(
        source,
        AudioPcmFormat {
            sample_rate: 16_000,
            channels: 2,
        },
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut cursor = OutputCursor::new(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    adapter.render(&mut consumer, &mut cursor, &mut [0.0; 512]);
    producer.pump();
    // The earlier, larger callback left 8192 prepared mix frames. Of these,
    // 768 are now in the 256-frame 16 kHz hardware buffer; the rest remain
    // queued. Report that actual backlog, without counting lookahead twice.
    assert_eq!(clock.output_latency_frames(), 8192);
    assert_eq!(clock.output_latency_seconds(), 8192.0 / 48_000.0);
    let mut adapter = FormatAdapter::new(
        source,
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        &acacia_audio_core::SpeakerLayout::for_channels(source.channels).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    adapter.render(&mut consumer, &mut cursor, &mut [0.0; 512]);
    producer.pump();
    assert_eq!(clock.output_latency_frames(), 8192 - 768);
}
