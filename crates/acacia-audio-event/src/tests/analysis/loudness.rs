use std::f32::consts::PI;
use std::sync::Arc;

use acacia_audio_mixer::analysis::loudness::filter::KWeighting;
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::{
    analysis::LoudnessHistogram, analysis::LoudnessSnapshot, analysis::loudness::LoudnessAnalyzer,
    analysis::loudness::LoudnessShared,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

const RATE: u32 = 48_000;
const HZ: f32 = 1000.0;

fn amplitude(dbfs: f32) -> f32 {
    10.0_f32.powf(dbfs / 20.0)
}

/// `seconds` of a sine at `hz` and `dbfs` peak in the channels `filled`
/// names, `channels` wide, sampled at `rate`.
fn tone(
    hz: f32,
    dbfs: f32,
    seconds: f32,
    channels: usize,
    filled: &[usize],
    rate: u32,
) -> Vec<f32> {
    let frames = (seconds * rate as f32).round() as usize;
    let peak = amplitude(dbfs);
    (0..frames)
        .flat_map(|frame| {
            let value = peak * (2.0 * PI * hz * frame as f32 / rate as f32).sin();
            (0..channels).map(move |channel| {
                if filled.contains(&channel) {
                    value
                } else {
                    0.0
                }
            })
        })
        .collect()
}

/// A stereo 1 kHz sine at `dbfs` peak in both channels, whole cycles long
/// when `seconds` is a multiple of 10 ms.
fn stereo(dbfs: f32, seconds: f32) -> Vec<f32> {
    tone(HZ, dbfs, seconds, 2, &[0, 1], RATE)
}

/// Feed 480-frame blocks like a callback would, from `start`, and return
/// the clock past the last frame.
fn feed(
    analyzer: &mut LoudnessAnalyzer,
    samples: &[f32],
    channels: usize,
    rate: u32,
    start: u64,
) -> u64 {
    let mut clock = start;
    for block in samples.chunks(480 * channels) {
        analyzer.analyze(block, channels, rate, clock);
        clock += (block.len() / channels) as u64;
    }
    clock
}

fn read(shared: &LoudnessShared) -> LoudnessSnapshot {
    shared.read().expect("a published reading")
}

#[track_caller]
fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} against {expected}"
    );
}

/// EBU Tech 3341 allows a true-peak meter 0.2 dB over and 0.4 dB under.
#[track_caller]
fn assert_true_peak(actual: f32, expected: f32) {
    assert!(
        actual <= expected + 0.2 && actual >= expected - 0.4,
        "true peak {actual} against {expected}"
    );
}

#[test]
fn the_k_weighting_at_48_khz_matches_the_published_coefficients() {
    let weighting = KWeighting::new(RATE);
    let expected = [
        (weighting.shelf.b[0], 1.535_124_859_586_97),
        (weighting.shelf.b[1], -2.691_696_189_406_38),
        (weighting.shelf.b[2], 1.198_392_810_852_85),
        (weighting.shelf.a[0], -1.690_659_293_182_41),
        (weighting.shelf.a[1], 0.732_480_774_215_85),
        (weighting.high_pass.b[0], 1.0),
        (weighting.high_pass.b[1], -2.0),
        (weighting.high_pass.b[2], 1.0),
        (weighting.high_pass.a[0], -1.990_047_454_833_98),
        (weighting.high_pass.a[1], 0.990_072_250_366_21),
    ];
    for (actual, expected) in expected {
        assert!(
            (actual - expected).abs() < 1e-6,
            "{actual} against {expected}"
        );
    }
}

#[test]
fn a_stereo_sine_at_minus_23_dbfs_reads_minus_23_lufs() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    assert!(shared.read().is_none());
    let end = feed(&mut analyzer, &stereo(-23.0, 10.0), 2, RATE, 1000);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 100);
    assert_eq!(snapshot.sample_rate, RATE);
    assert_eq!(snapshot.dsp_sample, end);
    assert_eq!(end, 1000 + 480_000);
    assert_close(snapshot.momentary_lufs, -23.0, 0.1, "momentary");
    assert_close(snapshot.short_term_lufs, -23.0, 0.1, "short-term");
    assert_close(snapshot.integrated_lufs, -23.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -23.0, 0.1, "max momentary");
    assert_close(snapshot.max_short_term_lufs, -23.0, 0.1, "max short-term");
    assert_true_peak(snapshot.true_peak_dbtp, -23.0);
}

#[test]
fn readings_wait_for_their_windows() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &stereo(-23.0, 0.3), 2, RATE, 0);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 3);
    assert_eq!(snapshot.momentary_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.short_term_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.integrated_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.max_momentary_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.loudness_range_lu, 0.0);
    assert_eq!(snapshot.percentile_10_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.percentile_95_lufs, f32::NEG_INFINITY);
    assert_true_peak(snapshot.true_peak_dbtp, -23.0);
    feed(&mut analyzer, &stereo(-23.0, 0.1), 2, RATE, 14_400);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 4);
    assert_close(snapshot.momentary_lufs, -23.0, 0.1, "momentary");
    assert_close(snapshot.integrated_lufs, -23.0, 0.1, "integrated");
    assert_eq!(snapshot.short_term_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.max_short_term_lufs, f32::NEG_INFINITY);
    feed(&mut analyzer, &stereo(-23.0, 2.6), 2, RATE, 19_200);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 30);
    assert_close(snapshot.short_term_lufs, -23.0, 0.1, "short-term");
    assert_close(snapshot.max_short_term_lufs, -23.0, 0.1, "max short-term");
}

#[test]
fn silence_never_lowers_the_integrated_loudness() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &stereo(-23.0, 20.0), 2, RATE, 0);
    feed(&mut analyzer, &vec![0.0; 2 * 3 * RATE as usize], 2, RATE, 0);
    let snapshot = read(&shared);
    assert!(
        snapshot.momentary_lufs < -70.0,
        "{}",
        snapshot.momentary_lufs
    );
    assert_close(
        snapshot.integrated_lufs,
        -23.0,
        0.1,
        "integrated over silence",
    );
    feed(&mut analyzer, &stereo(-23.0, 20.0), 2, RATE, 0);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 430);
    assert_close(snapshot.momentary_lufs, -23.0, 0.1, "momentary");
    assert_close(snapshot.integrated_lufs, -23.0, 0.1, "integrated");
}

#[test]
fn quiet_passages_fall_under_the_relative_gate() {
    // EBU Tech 3341 case 3, with the loud passage shortened.
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &stereo(-36.0, 2.0), 2, RATE, 0);
    assert_close(read(&shared).integrated_lufs, -36.0, 0.1, "quiet alone");
    feed(&mut analyzer, &stereo(-23.0, 50.0), 2, RATE, 0);
    feed(&mut analyzer, &stereo(-36.0, 2.0), 2, RATE, 0);
    let snapshot = read(&shared);
    assert_close(snapshot.momentary_lufs, -36.0, 0.1, "momentary");
    assert_close(snapshot.integrated_lufs, -23.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -23.0, 0.1, "max momentary");
}

#[test]
fn the_true_peak_sees_between_samples() {
    // A quarter-rate sine sampled an eighth of a cycle off its peaks: no
    // sample gets closer than 0.707 of them.
    let peak = 0.5_f32;
    let samples: Vec<f32> = (0..RATE as usize)
        .map(|n| peak * (PI / 2.0 * (n % 4) as f32 + PI / 4.0).sin())
        .collect();
    let sampled = samples.iter().fold(0.0_f32, |top, s| top.max(s.abs()));
    assert!((sampled - peak * 0.5_f32.sqrt()).abs() < 1e-3);
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::mono(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &samples, 1, RATE, 0);
    assert_true_peak(read(&shared).true_peak_dbtp, 20.0 * peak.log10());
}

#[test]
fn side_channels_weigh_more_and_the_lfe_nothing() {
    let cases: [(&[usize], f32); 3] = [
        (&[0], -26.0),
        (&[3], f32::NEG_INFINITY),
        (&[4], -26.0 + 10.0 * 1.41_f32.log10()),
    ];
    for (filled, expected) in cases {
        let mut analyzer = LoudnessAnalyzer::new(
            RATE,
            &acacia_audio_core::SpeakerLayout::surround_5_1(),
            None,
        )
        .unwrap();
        let shared = analyzer.shared();
        feed(
            &mut analyzer,
            &tone(HZ, -23.0, 1.0, 6, filled, RATE),
            6,
            RATE,
            0,
        );
        let actual = read(&shared).momentary_lufs;
        if expected.is_finite() {
            assert_close(actual, expected, 0.1, &format!("channels {filled:?}"));
        } else {
            assert_eq!(actual, f32::NEG_INFINITY, "channels {filled:?}");
        }
    }
}

#[test]
fn a_reset_forgets_what_was_heard() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    let end = feed(&mut analyzer, &stereo(-23.0, 5.0), 2, RATE, 0);
    assert_close(read(&shared).integrated_lufs, -23.0, 0.1, "before");
    shared.request_reset();
    assert_eq!(
        read(&shared).sequence,
        50,
        "the reset waits for the render thread"
    );
    feed(&mut analyzer, &stereo(-33.0, 0.05), 2, RATE, end);
    let cleared = read(&shared);
    assert_eq!(
        cleared,
        LoudnessSnapshot {
            sample_rate: RATE,
            dsp_sample: end,
            sequence: 51,
            ..LoudnessSnapshot::default()
        }
    );
    feed(&mut analyzer, &stereo(-33.0, 4.95), 2, RATE, end + 2400);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 101);
    assert_close(snapshot.integrated_lufs, -33.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -33.0, 0.1, "max momentary");
    assert_close(snapshot.max_short_term_lufs, -33.0, 0.1, "max short-term");
    assert_true_peak(snapshot.true_peak_dbtp, -33.0);
    analyzer.reset();
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 102);
    assert_eq!(snapshot.integrated_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.true_peak_dbtp, f32::NEG_INFINITY);
    let mut histogram = LoudnessHistogram::default();
    assert!(shared.read_histogram(&mut histogram));
    assert_eq!(histogram.snapshot, snapshot);
    assert!(histogram.counts.iter().all(|count| *count == 0));
}

#[test]
fn a_new_sample_rate_starts_the_measurement_over() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &stereo(-23.0, 1.0), 2, RATE, 0);
    assert_eq!(read(&shared).sequence, 10);
    feed(
        &mut analyzer,
        &tone(HZ, -33.0, 0.5, 2, &[0, 1], 44_100),
        2,
        44_100,
        48_000,
    );
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 16);
    assert_eq!(snapshot.sample_rate, 44_100);
    assert_eq!(snapshot.dsp_sample, 48_000 + 22_050);
    assert_close(snapshot.momentary_lufs, -33.0, 0.1, "momentary");
    assert_close(snapshot.integrated_lufs, -33.0, 0.1, "integrated");
    assert_close(snapshot.max_momentary_lufs, -33.0, 0.1, "max momentary");
    assert_true_peak(snapshot.true_peak_dbtp, -33.0);
}

#[test]
fn measuring_resetting_and_reading_never_allocate() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    let block = stereo(-23.0, 1.0);
    let none = MemoryOperations::default();
    assert_eq!(
        measure_memory_operations(|| analyzer.analyze(&block, 2, RATE, 0)),
        none
    );
    assert_eq!(
        measure_memory_operations(|| assert!(shared.read().is_some())),
        none
    );
    let mut histogram = LoudnessHistogram::default();
    assert!(shared.read_histogram(&mut histogram));
    assert_eq!(
        measure_memory_operations(|| assert!(shared.read_histogram(&mut histogram))),
        none
    );
    shared.request_reset();
    assert_eq!(
        measure_memory_operations(|| analyzer.analyze(&block, 2, RATE, 48_000)),
        none
    );
    assert_eq!(measure_memory_operations(|| analyzer.reset()), none);
    assert_eq!(
        measure_memory_operations(|| analyzer.analyze(&block, 2, 44_100, 96_000)),
        none
    );
}

#[test]
fn readers_never_see_two_publications_mixed() {
    let shared = Arc::new(LoudnessShared::default());
    let gate = Arc::new(std::sync::Barrier::new(2));
    let writer = {
        let shared = Arc::clone(&shared);
        let gate = Arc::clone(&gate);
        std::thread::spawn(move || {
            gate.wait();
            for publication in 1..=20_000_u64 {
                shared.publish(
                    &[publication as f32; 9],
                    &[publication; 1000],
                    publication as u32,
                    publication * 4800,
                );
            }
        })
    };
    // The writer waits for the reader to reach its loop, so the two overlap
    // whenever the scheduler allows; the last read comes after the writer is
    // done, so a run without overlap still sees the final publication.
    gate.wait();
    let mut consistent = 0;
    let mut histogram = LoudnessHistogram::default();
    loop {
        let finished = writer.is_finished();
        if let Some(snapshot) = shared.read() {
            let level = snapshot.sequence as f32;
            let levels = [
                snapshot.momentary_lufs,
                snapshot.short_term_lufs,
                snapshot.integrated_lufs,
                snapshot.max_momentary_lufs,
                snapshot.max_short_term_lufs,
                snapshot.true_peak_dbtp,
                snapshot.loudness_range_lu,
                snapshot.percentile_10_lufs,
                snapshot.percentile_95_lufs,
            ];
            assert_eq!(levels, [level; 9], "torn read at {}", snapshot.sequence);
            assert_eq!(u64::from(snapshot.sample_rate), snapshot.sequence);
            assert_eq!(snapshot.dsp_sample, snapshot.sequence * 4800);
            consistent += 1;
        }
        if shared.read_histogram(&mut histogram) {
            let snapshot = histogram.snapshot;
            assert!(
                histogram
                    .counts
                    .iter()
                    .all(|count| *count == snapshot.sequence)
            );
            assert_eq!(snapshot.percentile_10_lufs, snapshot.sequence as f32);
            assert_eq!(snapshot.percentile_95_lufs, snapshot.sequence as f32);
            assert_eq!(snapshot.dsp_sample, snapshot.sequence * 4800);
        }
        if finished {
            break;
        }
    }
    writer.join().unwrap();
    assert_eq!(shared.read().unwrap().sequence, 20_000);
    assert!(consistent > 0);
}

#[test]
fn an_empty_snapshot_is_silence() {
    let snapshot = LoudnessSnapshot::default();
    assert_eq!(snapshot.momentary_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.short_term_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.integrated_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.max_momentary_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.max_short_term_lufs, f32::NEG_INFINITY);
    assert_eq!(snapshot.true_peak_dbtp, f32::NEG_INFINITY);
    assert_eq!(snapshot.sequence, 0);
    assert_eq!(snapshot.dsp_sample, 0);
    assert_eq!(snapshot.sample_rate, 0);
}

#[test]
fn loudness_range_matches_the_ebu_3342_generated_signals() {
    // Each stereo 1 kHz segment lasts 20 seconds; table 1 of EBU Tech 3342.
    let cases: &[(&[f32], f32)] = &[
        (&[-20.0, -30.0], 10.0),
        (&[-20.0, -15.0], 5.0),
        (&[-40.0, -20.0], 20.0),
        (&[-50.0, -35.0, -20.0, -35.0, -50.0], 15.0),
    ];
    for &(levels, expected) in cases {
        let mut analyzer =
            LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
        let shared = analyzer.shared();
        let mut end = 0;
        for repeat in 1..=2 {
            for &level in levels {
                end = feed(&mut analyzer, &stereo(level, 20.0), 2, RATE, end);
            }
            let mut histogram = LoudnessHistogram::default();
            assert!(shared.read_histogram(&mut histogram));
            let snapshot = histogram.snapshot;
            assert_eq!(snapshot, read(&shared));
            assert_close(
                snapshot.loudness_range_lu,
                expected,
                1.0,
                "EBU loudness range",
            );
            assert_eq!(
                snapshot.loudness_range_lu,
                snapshot.percentile_95_lufs - snapshot.percentile_10_lufs
            );
            assert_eq!(
                histogram.counts.iter().sum::<u64>(),
                (levels.len() * repeat * 200 - 29) as u64
            );
        }
    }
}

#[test]
fn histogram_keeps_quiet_windows_that_percentiles_gate_out() {
    let mut analyzer =
        LoudnessAnalyzer::new(RATE, &acacia_audio_core::SpeakerLayout::stereo(), None).unwrap();
    let shared = analyzer.shared();
    let end = feed(&mut analyzer, &stereo(-65.0, 20.0), 2, RATE, 0);
    feed(&mut analyzer, &stereo(-20.0, 20.0), 2, RATE, end);
    let mut histogram = LoudnessHistogram::default();
    assert!(shared.read_histogram(&mut histogram));
    assert_eq!(histogram.counts.len(), LoudnessHistogram::BIN_COUNT);
    assert_eq!(histogram.counts.iter().sum::<u64>(), 371);
    assert!(histogram.counts[..100].iter().sum::<u64>() >= 170);
    assert!(histogram.snapshot.percentile_10_lufs > -40.0);
    assert_close(
        histogram.snapshot.percentile_95_lufs,
        -20.0,
        0.1,
        "upper percentile",
    );
    analyzer.reset();
    feed(&mut analyzer, &stereo(-80.0, 4.0), 2, RATE, 0);
    assert!(shared.read_histogram(&mut histogram));
    assert_eq!(histogram.counts.iter().sum::<u64>(), 0);
    assert_eq!(histogram.snapshot.percentile_10_lufs, f32::NEG_INFINITY);
    assert_eq!(histogram.snapshot.loudness_range_lu, 0.0);
}

#[path = "loudness_layout.rs"]
mod layout;
