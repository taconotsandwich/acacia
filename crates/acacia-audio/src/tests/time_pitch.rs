use super::*;
use crate::test_allocation::measure_memory_operations;

fn render(tempo: f64, pitch: f64, channels: usize) -> Vec<f32> {
    let mut processor =
        TimePitchProcessor::new(channels, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let mut output = Vec::with_capacity(200_000 * channels);
    let mut frame = [0.0; crate::dsp::MAX_CHANNELS];
    for position in 0..48_000 + WINDOW {
        let value = (std::f32::consts::TAU * 440.0 * position as f32 / 48_000.0).sin() * 0.5;
        let input = [value; crate::dsp::MAX_CHANNELS];
        assert!(processor.push(&input[..channels], tempo, pitch));
        while processor.pop(&mut frame[..channels]).is_some() {
            output.extend_from_slice(&frame[..channels]);
        }
    }
    output
}

#[test]
fn tempo_and_transposition_change_duration_and_frequency_independently() {
    for tempo in [0.25, 0.7, 1.0, 1.3, 4.0] {
        for pitch in [0.25, 1.0, 4.0] {
            let output = render(tempo, pitch, 1);
            let expected_frames = 48_064.0 / tempo;
            let pending = MAX_FILTER_LOOKAHEAD as f64 / pitch + HOP as f64 / tempo;
            assert!(
                (output.len() as f64 - expected_frames).abs() <= pending + 2.0,
                "tempo={tempo} pitch={pitch} length={}",
                output.len()
            );
            let clean = &output[4096..];
            assert!(clean.iter().all(|sample| sample.is_finite()));
            let crossings = clean
                .windows(2)
                .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
                .count();
            let frequency = crossings as f64 * 48_000.0 / clean.len() as f64;
            let expected = 440.0 * pitch;
            assert!(
                (frequency - expected).abs() / expected < 0.03,
                "tempo={tempo} pitch={pitch} frequency={frequency}"
            );
        }
    }
}

#[test]
fn centered_stereo_stays_centered() {
    let output = render(0.7, 1.3, 2);
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|pair| (pair[0] - pair[1]).abs() < 1e-6)
    );
}

#[test]
fn changing_rates_and_reset_keep_the_callback_allocation_free() {
    let mut processor =
        TimePitchProcessor::new(2, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let mut output = [0.0; 2];
    let operations = measure_memory_operations(|| {
        for index in 0..100_000 {
            if index % 20_000 == 0 {
                processor.reset();
            }
            let tempo = [0.25, 0.7, 1.3, 4.0][index / HOP % 4];
            let pitch = [4.0, 0.25, 1.7, 0.7][index / HOP % 4];
            let sample = (index as f32 * 0.137).sin();
            assert!(processor.push(&[sample, sample * 0.3], tempo, pitch));
            while processor.pop(&mut output).is_some() {
                assert!(output.iter().all(|sample| sample.is_finite()));
            }
        }
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn live_transposition_changes_keep_one_output_frame_per_input_after_priming() {
    let mut processor =
        TimePitchProcessor::new(1, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let mut output = [0.0];
    for index in 0..160_000 {
        let pitch = [0.25, 4.0, 0.31, 3.9, 1.0, 1.7][index / 79 % 6];
        assert!(processor.push(&[(index as f32 * 0.17).sin()], 1.0, pitch));
        if index >= TimePitchProcessor::pitch_latency() {
            assert!(
                processor.pop(&mut output).is_some(),
                "output starvation at frame {index}"
            );
        }
    }
}

#[test]
fn full_output_applies_backpressure_without_growing_or_losing_input() {
    let mut processor =
        TimePitchProcessor::new(1, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let mut consumed = 0;
    let operations = measure_memory_operations(|| {
        while processor.push(&[0.2], 0.25, 4.0) {
            consumed += 1;
            assert!(consumed < 20_000);
        }
        let filled = processor.filled;
        assert!(!processor.push(&[0.3], 0.25, 4.0));
        assert_eq!(processor.filled, filled);
        while processor.pop(&mut [0.0]).is_some() {}
        assert!(processor.push(&[0.3], 0.25, 4.0));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn source_positions_follow_tempo_without_counting_decoder_lookahead() {
    for tempo in [0.25, 0.7, 1.3, 4.0] {
        let mut processor =
            TimePitchProcessor::new(1, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
        let mut output = [0.0];
        let mut rendered = 0;
        for index in 0..32_000 {
            let pitch = [0.25, 4.0, 1.3][index / 113 % 3];
            assert!(processor.push(&[0.0], tempo, pitch));
            while let Some(position) = processor.pop(&mut output) {
                assert!((position.frame - rendered as f64 * tempo).abs() < 1e-7);
                assert!((position.step - tempo).abs() < 1e-9);
                assert!(position.frame < index as f64);
                rendered += 1;
            }
        }
        processor.reset();
        assert!(processor.pop(&mut output).is_none());
        for _ in 0..WINDOW * 2 {
            assert!(processor.push(&[0.0], tempo, 1.0));
            if let Some(position) = processor.pop(&mut output) {
                assert_eq!(position.frame, 0.0);
                break;
            }
        }
    }
}

#[test]
fn quality_windows_keep_rates_positions_and_callback_storage_bounded() {
    for window in [512, 4096] {
        let mut processor =
            TimePitchProcessor::new(2, 44_100, window, &crate::AudioMemory::default()).unwrap();
        let mut output = [0.0; 2];
        let mut rendered = 0;
        let operations = measure_memory_operations(|| {
            for index in 0..50_000 {
                let pitch = [0.25, 4.0, 1.3][index / 113 % 3];
                let value = (index as f32 * 0.07).sin();
                assert!(processor.push(&[value, -value], 0.7, pitch));
                while let Some(position) = processor.pop(&mut output) {
                    assert!((position.frame - rendered as f64 * 0.7).abs() < 1e-7);
                    assert!(output.iter().all(|sample| sample.is_finite()));
                    assert!((output[0] + output[1]).abs() < 1e-6);
                    rendered += 1;
                }
            }
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
    }
}

#[test]
fn changing_tempo_maps_each_output_interval_to_the_next_source_position() {
    let mut processor =
        TimePitchProcessor::new(1, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let mut previous: Option<SourcePosition> = None;
    let mut output = [0.0];
    for index in 0..64_000 {
        let tempo = [0.25, 4.0, 0.7, 1.3][index / 173 % 4];
        let pitch = [4.0, 0.25, 1.3][index / 113 % 3];
        assert!(processor.push(&[0.0], tempo, pitch));
        while let Some(position) = processor.pop(&mut output) {
            if let Some(previous) = previous {
                assert!((position.frame - previous.frame - previous.step).abs() < 1e-9);
            }
            assert!((0.25 - 1e-9..=4.0 + 1e-9).contains(&position.step));
            previous = Some(position);
        }
    }
}

#[test]
fn processed_loop_markers_use_audible_source_time_at_fractional_tempo() {
    let mut processor =
        TimePitchProcessor::new(1, 48_000, WINDOW, &crate::AudioMemory::default()).unwrap();
    let monitor =
        crate::VoiceMonitor::new(&[0.05], 48_000, 0.0, 0.0, &crate::AudioMemory::default())
            .unwrap();
    let mut writer = monitor.take_marker_writer().unwrap();
    let mut output = [0.0];
    let mut rendered = 0u64;
    for index in 0..32_000 {
        let pitch = [0.25, 4.0, 1.3][index / 113 % 3];
        assert!(processor.push(&[0.0], 0.7, pitch));
        while let Some(position) = processor.pop(&mut output) {
            monitor.record_progress(
                crate::voice::monitor::RenderProgress {
                    start: position.frame % 4800.0 / 48_000.0,
                    end: (position.frame + position.step) % 4800.0 / 48_000.0,
                    step: position.step / 48_000.0,
                    frames: 1,
                    dsp_sample: 100 + rendered,
                    loop_region: Some(0.0..0.1),
                    looping: true,
                },
                Some(&mut writer),
            );
            rendered += 1;
        }
    }
    let mut iteration = 0;
    while let Some(marker) = monitor.poll_marker() {
        let expected = 100 + ((2400.0 + iteration as f64 * 4800.0) / 0.7).ceil() as u64;
        assert_eq!(marker.dsp_sample, expected);
        iteration += 1;
    }
    assert!(iteration >= 6);
    assert_eq!(monitor.dropped_markers(), 0);
    assert!((monitor.played_seconds() - rendered as f64 * 0.7 / 48_000.0).abs() < 1e-9);
}
