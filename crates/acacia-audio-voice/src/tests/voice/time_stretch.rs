use super::mapping::SourceFrame;
use super::processor::{InputFrame, PreparedTimeStretch};
use super::*;
use crate::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_core::resample::{
    ResampleHistory, ResampleScratch, ResampleSpec, convert_source_format_into,
    streaming_input_frames,
};

fn sample(index: u64) -> f32 {
    (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.5
}

fn buffered_input(index: &mut u64, length: u64, samples: &mut [f32]) -> InputFrame {
    if *index >= length {
        return InputFrame::End;
    }
    samples[0] = sample(*index);
    let position = SourceFrame {
        start: *index as f64,
        end: (*index + 1) as f64,
        advanced: 1.0,
        ..Default::default()
    };
    *index += 1;
    InputFrame::Frame { position }
}

#[test]
fn native_processing_and_playback_rate_preserve_finite_clip_duration_and_source_end() {
    const LENGTH: u64 = 24_000;
    for (tempo, transpose, rate, quality) in [
        (0.7, 0.0, 1.0, TimeStretchQuality::Balanced),
        (1.3, 7.0, 1.0, TimeStretchQuality::LowLatency),
        (1.0, -12.0, 1.5, TimeStretchQuality::HighQuality),
        (4.0, 24.0, 0.75, TimeStretchQuality::Balanced),
    ] {
        let options = TimeStretchOptions {
            tempo,
            transpose_semitones: transpose,
            quality,
        };
        let mut source = PreparedTimeStretch::new(
            options,
            1,
            48_000,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let mut resample =
            ResampleScratch::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let mut history = ResampleHistory::default();
        let mut converted = Vec::with_capacity(1);
        let mut output = Vec::with_capacity(100_000);
        let mut phase = 0.0;
        let mut position = 0.0;
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                loop {
                    let requested = streaming_input_frames(1, phase, 48_000.0 * rate, 44_100);
                    source.fill(requested, None, |index, samples| {
                        buffered_input(index, LENGTH, samples)
                    });
                    if source.available_frames() == 0 && source.ended() {
                        break;
                    }
                    let next = convert_source_format_into(
                        source.samples(),
                        ResampleSpec {
                            mix_matrix: None,
                            render_samples: true,
                            history: history.samples(),
                            input_channels: 1,
                            source_rate: (48_000.0 * rate).into(),
                            output_rate: 44_100,
                            source_phase: phase,
                            output_channels: 1,
                            max_output_frames: 1,
                        },
                        &mut converted,
                        &mut resample,
                    );
                    assert_eq!(converted.len(), 1);
                    let native = source.input_position(next);
                    position = source.mapping.position(native);
                    let consumed = (next.floor() as usize).min(source.available_frames());
                    history.advance(source.samples(), consumed, 1);
                    source.discard(consumed);
                    phase = next - consumed as f64;
                    output.push(converted[0]);
                    assert!(output.len() < 100_000);
                }
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let expected_length = LENGTH as f64 / f64::from(tempo) / rate * 44_100.0 / 48_000.0;
        assert!(
            (output.len() as f64 - expected_length).abs() <= 2.0,
            "tempo={tempo} rate={rate} length={} expected={expected_length}",
            output.len()
        );
        assert_eq!(position, LENGTH as f64);
        let clean = &output[2000..];
        let crossings = clean
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        let frequency = crossings as f64 * 44_100.0 / clean.len() as f64;
        let expected = 440.0 * options.pitch_ratio() * rate;
        assert!(
            (frequency / expected - 1.0).abs() < 0.04,
            "tempo={tempo} transpose={transpose} rate={rate}: frequency={frequency}"
        );
    }
}

#[test]
fn a_temporary_input_gap_retains_analysis_until_more_pcm_arrives() {
    let mut source = PreparedTimeStretch::new(
        TimeStretchOptions::default(),
        1,
        48_000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    source.fill(16, None, |index, samples| {
        if *index < 1000 {
            buffered_input(index, 4000, samples)
        } else {
            InputFrame::Pending
        }
    });
    assert_eq!(source.available_frames(), 0);
    assert!(!source.ended());
    assert_eq!(source.read_frame, 1000);
    source.fill(16, None, |index, samples| {
        buffered_input(index, 4000, samples)
    });
    assert_eq!(source.available_frames(), 16);
    assert_eq!(source.input_position(0.0), 0.0);
    assert_eq!(source.mapping.position(source.input_position(16.0)), 16.0);
}

#[test]
fn reset_rebases_source_mapping_without_reallocating() {
    let mut source = PreparedTimeStretch::new(
        TimeStretchOptions {
            tempo: 0.7,
            ..Default::default()
        },
        1,
        48_000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    source.fill(128, None, |index, samples| {
        buffered_input(index, 48_000, samples)
    });
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        source.reset(12_345);
        source.fill(128, None, |index, samples| {
            buffered_input(index, 48_000, samples)
        });
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(
        source.mapping.position(source.input_position(0.0)),
        12_345.0
    );
}
