use super::*;
use acacia_audio_pcm::AudioTimestampSource;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn timestamp(frame: usize, rate: u32) -> CaptureTimestamp {
    CaptureTimestamp {
        host_time_nanos: 1_000_000_000 + (frame as u64 * 1_000_000_000 / u64::from(rate)),
        callback_delay_nanos: 100_000_000,
        source: AudioTimestampSource::Host,
    }
}

#[test]
fn replacement_formats_convert_without_allocation_or_callback_size_dependence() {
    for (rate, channels) in [(24_000, 1), (44_100, 2), (96_000, 2), (48_000, 1)] {
        let source = AudioPcmFormat {
            sample_rate: rate,
            channels,
        };
        let destination = AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        };
        let input: Vec<_> = (0..4096)
            .flat_map(|frame| std::iter::repeat_n((frame as f32 * 0.03).sin() * 0.25, usize::from(channels)))
            .collect();
        let mut whole = CaptureAdapter::new(source, destination, None, None).unwrap();
        let mut expected = Vec::with_capacity(32_768);
        let mut split = CaptureAdapter::new(source, destination, None, None).unwrap();
        let mut actual = Vec::with_capacity(32_768);
        let mut stamps = Vec::with_capacity(8192);
        let operations = measure_memory_operations(|| {
            whole.push(&input, timestamp(0, rate), |samples, _| {
                expected.extend_from_slice(samples)
            });
            let mut offset = 0;
            for chunk in input.chunks(37 * usize::from(channels)) {
                split.push(chunk, timestamp(offset, rate), |samples, time| {
                    stamps.push((actual.len() / 2, time.host_time_nanos));
                    actual.extend_from_slice(samples);
                });
                offset += chunk.len() / usize::from(channels);
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(&expected) {
            assert!((a - b).abs() < 1e-5);
        }
        assert!(actual.len() / 2 > (3800_u64 * 48_000 / u64::from(rate)) as usize);
        for (frame, nanos) in stamps {
            let expected = 1_000_000_000 + frame as u64 * 1_000_000_000 / 48_000;
            assert!(nanos.abs_diff(expected) <= 2, "rate {rate}: {frame} {nanos} {expected}");
        }
    }
}

#[test]
fn a_discontinuity_discards_filter_history_and_uses_the_new_host_time() {
    let format = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let source = AudioPcmFormat {
        sample_rate: 44_100,
        channels: 1,
    };
    let mut adapter = CaptureAdapter::new(source, format, None, None).unwrap();
    adapter.push(&[1.0; 512], timestamp(0, 44_100), |_, _| {});
    adapter.reset();
    let mut seen = false;
    adapter.push(&[0.0; 512], timestamp(44_100, 44_100), |samples, time| {
        assert!(samples.iter().all(|sample| *sample == 0.0));
        if !seen {
            assert_eq!(time.host_time_nanos, 2_000_000_000);
        }
        seen = true;
    });
    assert!(seen);
}

#[test]
fn overlapping_host_blocks_keep_delivered_frame_timestamps_monotonic() {
    for rate in [44_100, 48_000, 96_000] {
        let mut adapter = CaptureAdapter::new(
            AudioPcmFormat {
                sample_rate: rate,
                channels: 1,
            },
            AudioPcmFormat {
                sample_rate: 48_000,
                channels: 1,
            },
            None,
            None,
        )
        .unwrap();
        let mut continuous = CaptureAdapter::new(adapter.source, adapter.destination, None, None).unwrap();
        let mut expected_frames = 0;
        continuous.push(&[0.25; 2048], timestamp(0, rate), |samples, _| {
            expected_frames += samples.len();
        });
        let mut end = 0;
        let mut frames = 0;
        let mut corrected = false;
        let mut recovered = false;
        let operations = measure_memory_operations(|| {
            // JACK may repeat a callback's first-frame timestamp when a new
            // route increases capture latency. Frame times within each block
            // still advance, including partial reads of resampled blocks.
            for (callback, source_frame) in [0, 0, 1024, 1536].into_iter().enumerate() {
                adapter.push(&[0.25; 512], timestamp(source_frame, rate), |samples, time| {
                    assert!(
                        time.host_time_nanos >= end,
                        "rate={rate}, callback={callback}, start={}, preceding_end={end}",
                        time.host_time_nanos
                    );
                    assert!(samples.iter().all(|sample| (*sample - 0.25).abs() < 1e-5));
                    end = time.host_time_nanos + samples.len() as u64 * 1_000_000_000 / 48_000;
                    frames += samples.len();
                    corrected |= callback == 1 && time.source == AudioTimestampSource::Estimated;
                    recovered |= callback == 3 && time.source == AudioTimestampSource::Host;
                });
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(frames, expected_frames);
        assert!(frames > 0);
        assert!(corrected && recovered);
        adapter.reset();
        let mut first = true;
        adapter.push(&[0.0; 512], timestamp(0, rate), |_, time| {
            if first {
                assert_eq!(time.host_time_nanos, 1_000_000_000);
                assert_eq!(time.source, AudioTimestampSource::Host);
                first = false;
            }
        });
        assert!(!first);
    }
}

#[test]
fn wide_replacement_capture_preserves_channels_without_callback_allocation() {
    for channels in [12, 64] {
        for rate in [44_100, 96_000] {
            let source = AudioPcmFormat {
                sample_rate: rate,
                channels,
            };
            let destination = AudioPcmFormat {
                sample_rate: 48_000,
                channels,
            };
            let width = usize::from(channels);
            let input: Vec<_> = (0..2048)
                .flat_map(|frame| {
                    (0..width).map(move |channel| (frame as f32 * (channel + 1) as f32 * 0.001).sin() * 0.25)
                })
                .collect();
            let mut whole = CaptureAdapter::new(source, destination, None, None).unwrap();
            let mut split = CaptureAdapter::new(source, destination, None, None).unwrap();
            let mut expected = Vec::with_capacity(4096 * width);
            let mut actual = Vec::with_capacity(4096 * width);
            let mut stamps = Vec::with_capacity(4096);
            let silence = vec![0.0; 512 * width];
            let operations = measure_memory_operations(|| {
                whole.push(&input, timestamp(0, rate), |samples, _| {
                    expected.extend_from_slice(samples)
                });
                let mut offset = 0;
                for chunk in input.chunks(37 * width) {
                    split.push(chunk, timestamp(offset, rate), |samples, time| {
                        stamps.push((actual.len() / width, time.host_time_nanos));
                        actual.extend_from_slice(samples);
                    });
                    offset += chunk.len() / width;
                }
                split.reset();
                let mut reset_frames = 0;
                split.push(&silence, timestamp(rate as usize, rate), |samples, time| {
                    assert!(samples.iter().all(|sample| *sample == 0.0));
                    if reset_frames == 0 {
                        assert_eq!(time.host_time_nanos, 2_000_000_000);
                    }
                    reset_frames += samples.len() / width;
                });
                assert!(reset_frames > 0);
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(actual.len(), expected.len());
            for (a, b) in actual.iter().zip(expected) {
                assert!((a - b).abs() < 1e-5);
            }
            for channel in 0..width {
                assert!(actual.chunks_exact(width).any(|frame| frame[channel].abs() > 0.1));
            }
            for (frame, nanos) in stamps {
                assert!(nanos.abs_diff(1_000_000_000 + frame as u64 * 1_000_000_000 / 48_000) <= 2);
            }
        }
    }
}

#[test]
fn device_capture_conversion_admits_storage_before_allocating() {
    for channels in [1, 9, 64] {
        let memory = acacia_audio_core::AudioMemory::default();
        memory
            .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), 0)
            .unwrap();
        let source = AudioPcmFormat {
            sample_rate: 44_100,
            channels,
        };
        let destination = AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        };
        let mut bytes = 0;
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            match CaptureAdapter::new(source, destination, None, Some(&memory)) {
                Err(acacia_audio_core::AudioError::MemoryBudget {
                    category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
                    requested,
                    available: 0,
                }) => bytes = requested,
                _ => panic!("capture adapter did not preserve its admission failure"),
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(bytes > 0);
        memory
            .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), bytes)
            .unwrap();
        let adapter = CaptureAdapter::new(source, destination, None, Some(&memory)).unwrap();
        assert_eq!(
            memory
                .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
                .reserved_bytes,
            bytes
        );
        assert_eq!(
            memory.usage(None).reserved_bytes,
            bytes + {
                let memory = acacia_audio_core::AudioMemory::default();
                let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
                memory.usage(None).reserved_bytes
            }
        );
        assert!(matches!(
            CaptureAdapter::new(source, destination, None, Some(&memory)),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
        drop(adapter);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn matching_device_capture_format_passes_through_without_storage() {
    let memory = acacia_audio_core::AudioMemory::default();
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Streams), 0)
        .unwrap();
    let samples = [0.25; 128];
    let mut captured = 0;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let format = AudioPcmFormat {
            sample_rate: 48_000,
            channels: 64,
        };
        let mut adapter = CaptureAdapter::new(format, format, None, Some(&memory)).unwrap();
        adapter.push(
            &samples,
            CaptureTimestamp {
                host_time_nanos: 10_000_000,
                callback_delay_nanos: 0,
                source: AudioTimestampSource::Host,
            },
            |block, _| {
                assert_eq!(block.as_ptr(), samples.as_ptr());
                captured += block.len();
            },
        );
        adapter.reset();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(captured, samples.len());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).rejected_allocations, 0);
}

#[test]
fn selecting_a_device_channel_preserves_samples_timestamps_and_callback_bounds() {
    for rate in [44_100, 48_000, 96_000] {
        let source = AudioPcmFormat {
            sample_rate: rate,
            channels: 4,
        };
        let destination = AudioPcmFormat {
            sample_rate: 48_000,
            channels: 1,
        };
        let mono: Vec<_> = (0..4096).map(|frame| (frame as f32 * 0.03).sin() * 0.25).collect();
        let device: Vec<_> = mono.iter().flat_map(|sample| [1.0, -1.0, *sample, -*sample]).collect();
        let mut selected = CaptureAdapter::new(source, destination, Some(2), None).unwrap();
        let mut reference =
            CaptureAdapter::new(AudioPcmFormat { channels: 1, ..source }, destination, None, None).unwrap();
        let mut expected = Vec::with_capacity(8192);
        let mut actual = Vec::with_capacity(8192);
        let mut stamps = Vec::with_capacity(8192);
        let operations = measure_memory_operations(|| {
            reference.push(&mono, timestamp(0, rate), |block, _| expected.extend_from_slice(block));
            for (index, block) in device.chunks(37 * 4).enumerate() {
                selected.push(block, timestamp(index * 37, rate), |block, time| {
                    stamps.push((actual.len(), time.host_time_nanos));
                    actual.extend_from_slice(block);
                });
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(actual.len(), expected.len());
        assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5));
        for (frame, time) in stamps {
            assert!(time.abs_diff(1_000_000_000 + frame as u64 * 1_000_000_000 / 48_000) <= 2);
        }
        assert!(CaptureAdapter::new(AudioPcmFormat { channels: 2, ..source }, destination, Some(2), None).is_err());
        selected.reset();
        let mut samples = 0;
        selected.push(
            &[1.0, 1.0, 0.0, 1.0].repeat(1024),
            timestamp(rate as usize, rate),
            |block, time| {
                if samples == 0 {
                    assert_eq!(time.host_time_nanos, 2_000_000_000);
                }
                assert!(block.iter().all(|sample| *sample == 0.0));
                samples += block.len();
            },
        );
        assert!(samples > 0);
    }
}

#[test]
fn matching_multichannel_passthrough_advances_output_timestamps_by_frame_count() {
    let format = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let mut adapter = CaptureAdapter::new(format, format, None, None).unwrap();
    let samples = [0.25; 96];
    let mut first_time = None;
    adapter.push(
        &samples,
        CaptureTimestamp {
            host_time_nanos: 1_000_000_000,
            callback_delay_nanos: 0,
            source: AudioTimestampSource::Host,
        },
        |_, time| first_time = Some(time),
    );
    assert_eq!(first_time.unwrap().host_time_nanos, 1_000_000_000);

    let mut second_time = None;
    adapter.push(
        &samples,
        CaptureTimestamp {
            host_time_nanos: 1_002_000_000,
            callback_delay_nanos: 0,
            source: AudioTimestampSource::Host,
        },
        |_, time| second_time = Some(time),
    );
    let second = second_time.unwrap();
    assert_eq!(second.host_time_nanos, 1_002_000_000);
    assert_eq!(second.source, AudioTimestampSource::Host);
}
