use super::*;
use acacia_audio_core::AudioSpeakerLayout;

const RATE: u32 = 48_000;

/// `seconds` of a 1 kHz sine at `dbfs` peak in each of `channels`, one
/// exact cycle every `rate / 1000` frames.
fn tone(dbfs: f64, seconds: f64, channels: usize, rate: u32) -> Vec<f32> {
    let peak = 10.0_f64.powf(dbfs / 20.0);
    let period = (rate / 1000) as usize;
    let frames = (seconds * f64::from(rate)).round() as usize;
    (0..frames)
        .flat_map(|frame| {
            let phase = std::f64::consts::TAU * (frame % period) as f64 / period as f64;
            std::iter::repeat_n((peak * phase.sin()) as f32, channels)
        })
        .collect()
}

/// Feed 10 ms callbacks from `start` and return the clock past the last frame.
fn feed(analyzer: &mut LoudnessAnalyzer, samples: &[f32], channels: usize, rate: u32, start: u64) -> u64 {
    let mut clock = start;
    for block in samples.chunks(rate as usize / 100 * channels) {
        analyzer.analyze(block, channels, rate, clock);
        clock += (block.len() / channels) as u64;
    }
    clock
}

fn stereo() -> LoudnessAnalyzer {
    LoudnessAnalyzer::new(RATE, &AudioSpeakerLayout::stereo(), None).unwrap()
}

#[track_caller]
fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} against {expected}"
    );
}

#[test]
fn a_stereo_sine_at_minus_23_dbfs_reads_minus_23_lufs() {
    let mut analyzer = stereo();
    let end = feed(&mut analyzer, &tone(-23.0, 5.0, 2, RATE), 2, RATE, 1000);
    let snapshot = analyzer.shared.read().unwrap();
    assert_eq!(snapshot.sequence, 50);
    assert_eq!(snapshot.dsp_sample, end);
    assert_close(snapshot.momentary_lufs, -23.0, 0.1, "momentary");
    assert_close(snapshot.short_term_lufs, -23.0, 0.1, "short-term");
    assert_close(snapshot.integrated_lufs, -23.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -23.0, 0.1, "max momentary");
    assert_close(snapshot.max_short_term_lufs, -23.0, 0.1, "max short-term");
}

#[test]
fn blocks_under_the_relative_gate_leave_the_integrated_loudness() {
    let mut analyzer = stereo();
    let end = feed(&mut analyzer, &tone(-36.0, 3.0, 2, RATE), 2, RATE, 0);
    assert_close(
        analyzer.shared.read().unwrap().integrated_lufs,
        -36.0,
        0.1,
        "quiet alone",
    );
    feed(&mut analyzer, &tone(-23.0, 20.0, 2, RATE), 2, RATE, end);
    // Ungated, the 3 s at -36 LUFS would pull the reading near -23.6 LUFS.
    assert_close(analyzer.shared.read().unwrap().integrated_lufs, -23.0, 0.1, "gated");
}

#[test]
fn the_range_spans_the_10th_to_95th_percentile_of_short_term_windows() {
    let mut analyzer = stereo();
    let end = feed(&mut analyzer, &tone(-20.0, 10.0, 2, RATE), 2, RATE, 0);
    feed(&mut analyzer, &tone(-30.0, 10.0, 2, RATE), 2, RATE, end);
    let mut histogram = AudioLoudnessHistogram::default();
    assert!(analyzer.shared.read_histogram(&mut histogram));
    let snapshot = histogram.snapshot;
    // One short-term window per block once 3 s have arrived: 200 - 29.
    assert_eq!(histogram.counts.iter().sum::<u64>(), 171);
    assert_close(snapshot.percentile_95_lufs, -20.0, 0.1, "95th percentile");
    assert_close(snapshot.percentile_10_lufs, -30.0, 0.1, "10th percentile");
    assert_eq!(
        snapshot.loudness_range_lu,
        snapshot.percentile_95_lufs - snapshot.percentile_10_lufs
    );
}

#[test]
fn a_reset_forgets_every_window_and_histogram() {
    let mut analyzer = stereo();
    let end = feed(&mut analyzer, &tone(-23.0, 5.0, 2, RATE), 2, RATE, 0);
    analyzer.reset();
    let mut histogram = AudioLoudnessHistogram::default();
    assert!(analyzer.shared.read_histogram(&mut histogram));
    assert!(histogram.counts.iter().all(|count| *count == 0));
    assert_eq!(histogram.snapshot.integrated_lufs, f32::NEG_INFINITY);
    feed(&mut analyzer, &tone(-33.0, 1.0, 2, RATE), 2, RATE, end);
    let snapshot = analyzer.shared.read().unwrap();
    assert_close(snapshot.integrated_lufs, -33.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -33.0, 0.1, "max momentary");
}

#[test]
fn the_true_peak_oversamples_below_192_khz_only() {
    // A quarter-rate sine sampled an eighth of a cycle off its peaks: no
    // sample reaches more than 0.707 of them.
    let peak = 0.5_f32;
    for rate in [48_000, 96_000, 192_000] {
        let samples: Vec<f32> = (0..rate as usize)
            .map(|n| peak * (std::f32::consts::FRAC_PI_2 * (n % 4) as f32 + std::f32::consts::FRAC_PI_4).sin())
            .collect();
        let mut analyzer = LoudnessAnalyzer::new(rate, &AudioSpeakerLayout::mono(), None).unwrap();
        feed(&mut analyzer, &samples, 1, rate, 0);
        let measured = analyzer.shared.read().unwrap().true_peak_dbtp;
        if rate < 192_000 {
            // EBU Tech 3341 allows a true-peak meter 0.2 dB over and 0.4 dB under.
            let expected = 20.0 * peak.log10();
            assert!(
                measured <= expected + 0.2 && measured >= expected - 0.4,
                "{rate} Hz: {measured} against {expected}"
            );
        } else {
            let sampled = samples.iter().fold(0.0_f32, |top, sample| top.max(sample.abs()));
            assert_eq!(measured, dbtp(sampled), "{rate} Hz reads the sample peak");
        }
    }
}
