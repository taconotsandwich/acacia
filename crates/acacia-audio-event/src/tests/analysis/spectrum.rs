use std::f32::consts::PI;
use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
use acacia_audio_mixer::{
    analysis::SpectrumOptions, analysis::SpectrumSnapshot, analysis::SpectrumWindow,
    analysis::spectrum::SpectrumAnalyzer, analysis::spectrum::SpectrumShared,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

const RATE: u32 = 48_000;
const WINDOW: usize = 2048;
const BIN: usize = 43;

fn options(window: SpectrumWindow) -> SpectrumOptions {
    SpectrumOptions {
        window_size: WINDOW,
        window,
        hop_size: 1024,
        ..Default::default()
    }
}

fn bin_hz(bin: usize) -> f32 {
    bin as f32 * RATE as f32 / WINDOW as f32
}

/// `frames` frames of a sine at `amplitude` centered on `bin`, `channels`
/// wide, the second channel scaled by `right`.
fn sine(bin: usize, amplitude: f32, frames: usize, channels: usize, right: f32) -> Vec<f32> {
    let hz = bin_hz(bin);
    (0..frames)
        .flat_map(|frame| {
            let value = amplitude * (2.0 * PI * hz * frame as f32 / RATE as f32).sin();
            (0..channels).map(move |channel| if channel == 1 { value * right } else { value })
        })
        .collect()
}

/// Feed blocks of 512 frames, like the render callback.
fn feed(analyzer: &mut SpectrumAnalyzer, samples: &[f32], channels: usize, start_sample: u64) {
    for (index, block) in samples.chunks(512 * channels).enumerate() {
        analyzer.analyze(block, channels, RATE, start_sample + (index * 512) as u64);
    }
}

fn read(shared: &SpectrumShared) -> SpectrumSnapshot {
    let mut snapshot = SpectrumSnapshot::default();
    assert!(shared.read_into(&mut snapshot), "nothing published");
    snapshot
}

#[test]
fn a_sine_centered_on_a_bin_reads_its_amplitude_there_with_every_window() {
    for window in [
        SpectrumWindow::Rectangular,
        SpectrumWindow::Hann,
        SpectrumWindow::Hamming,
        SpectrumWindow::Blackman,
        SpectrumWindow::Triangle,
        SpectrumWindow::BlackmanHarris,
    ] {
        let mut analyzer = SpectrumAnalyzer::new(&options(window), RATE, None).unwrap();
        let shared = analyzer.shared();
        feed(&mut analyzer, &sine(BIN, 0.5, 4096, 2, 1.0), 2, 1000);
        let snapshot = read(&shared);
        assert_eq!(snapshot.magnitudes.len(), WINDOW / 2 + 1);
        assert_eq!(snapshot.window_size, WINDOW);
        assert_eq!(snapshot.sample_rate, RATE);
        assert_eq!(snapshot.sequence, 4);
        assert_eq!(snapshot.dsp_sample, 1000 + 4096);
        let (hz, magnitude) = snapshot.peak().unwrap();
        assert_eq!(hz, bin_hz(BIN));
        assert!((magnitude - 0.5).abs() < 0.005, "{window:?}: {magnitude}");
        let nearby = snapshot.magnitude_at(bin_hz(BIN) + 3.0);
        assert!((nearby - 0.5).abs() < 0.005, "{window:?}: {nearby}");
        let rms = 0.5 / 2.0_f32.sqrt();
        assert!(
            (snapshot.rms - rms).abs() < 0.002,
            "{window:?}: {}",
            snapshot.rms
        );
        for (bin, magnitude) in snapshot.magnitudes.iter().enumerate() {
            if bin.abs_diff(BIN) > 3 {
                let bound = if window == SpectrumWindow::Triangle {
                    0.025
                } else {
                    1e-3
                };
                assert!(
                    *magnitude < bound,
                    "{window:?}: bin {bin} reads {magnitude}"
                );
            }
        }
        let centroid = snapshot.centroid_hz();
        assert!(
            (centroid - bin_hz(BIN)).abs() < snapshot.bin_width_hz() / 4.0,
            "{window:?}: {centroid}"
        );
    }
}

#[test]
fn opposite_channels_cancel_in_the_mono_downmix() {
    let mut analyzer = SpectrumAnalyzer::new(&options(SpectrumWindow::Hann), RATE, None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &sine(BIN, 0.5, WINDOW, 2, -1.0), 2, 0);
    let snapshot = read(&shared);
    assert!(
        snapshot
            .magnitudes
            .iter()
            .all(|magnitude| *magnitude < 1e-6)
    );
    assert!(snapshot.rms < 1e-6);
    assert_eq!(snapshot.centroid_hz(), 0.0);
}

#[test]
fn nothing_is_published_before_the_first_hop_completes() {
    let mut analyzer = SpectrumAnalyzer::new(&options(SpectrumWindow::Hann), RATE, None).unwrap();
    let shared = analyzer.shared();
    let mut snapshot = SpectrumSnapshot::default();
    assert!(!shared.read_into(&mut snapshot));
    analyzer.analyze(&sine(BIN, 0.5, 1023, 1, 1.0), 1, RATE, 0);
    assert!(!shared.read_into(&mut snapshot));
    assert!(snapshot.magnitudes.is_empty());
    analyzer.analyze(&[0.0], 1, RATE, 1023);
    assert!(shared.read_into(&mut snapshot));
    assert_eq!(snapshot.sequence, 1);
    assert_eq!(snapshot.dsp_sample, 1024);
}

#[test]
fn a_zero_hop_means_half_the_window() {
    let options = SpectrumOptions {
        window_size: 256,
        hop_size: 0,
        ..Default::default()
    };
    let mut analyzer = SpectrumAnalyzer::new(&options, RATE, None).unwrap();
    let shared = analyzer.shared();
    let mut snapshot = SpectrumSnapshot::default();
    analyzer.analyze(&[0.0; 127], 1, RATE, 0);
    assert!(!shared.read_into(&mut snapshot));
    analyzer.analyze(&[0.0; 1], 1, RATE, 127);
    assert!(shared.read_into(&mut snapshot));
    assert_eq!(snapshot.magnitudes.len(), 129);
    assert_eq!(snapshot.bin_width_hz(), RATE as f32 / 256.0);
    assert_eq!(snapshot.dsp_sample, 128);
}

#[test]
fn reset_forgets_the_window_but_keeps_counting() {
    let mut analyzer = SpectrumAnalyzer::new(&options(SpectrumWindow::Hann), RATE, None).unwrap();
    let shared = analyzer.shared();
    feed(&mut analyzer, &sine(BIN, 0.5, WINDOW, 1, 1.0), 1, 0);
    assert!(read(&shared).peak().unwrap().1 > 0.4);
    analyzer.reset();
    analyzer.analyze(&vec![0.0; 1024], 1, RATE, WINDOW as u64);
    let snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 3);
    assert!(
        snapshot
            .magnitudes
            .iter()
            .all(|magnitude| *magnitude == 0.0)
    );
    assert_eq!(snapshot.rms, 0.0);
}

#[test]
fn options_are_checked_before_anything_is_built() {
    let rejected = [
        (
            SpectrumOptions {
                window_size: 1000,
                ..Default::default()
            },
            "window_size",
        ),
        (
            SpectrumOptions {
                window_size: 64,
                ..Default::default()
            },
            "window_size",
        ),
        (
            SpectrumOptions {
                window_size: 32_768,
                ..Default::default()
            },
            "window_size",
        ),
        (
            SpectrumOptions {
                window_size: 256,
                hop_size: 257,
                ..Default::default()
            },
            "hop_size",
        ),
    ];
    for (options, expected) in rejected {
        let error = SpectrumAnalyzer::new(&options, RATE, None)
            .err()
            .expect("rejected options");
        assert!(
            matches!(error, AudioError::InvalidParameter { name, .. } if name == expected),
            "{options:?}: {error}"
        );
    }
    let defaults = SpectrumOptions::default();
    assert_eq!(defaults.window_size, 2048);
    assert_eq!(defaults.window, SpectrumWindow::Hann);
    assert_eq!(defaults.hop_size, 0);
    assert!(SpectrumAnalyzer::new(&defaults, RATE, None).is_ok());
}

#[test]
fn analyzing_resetting_and_reading_never_allocate() {
    let mut analyzer =
        SpectrumAnalyzer::new(&options(SpectrumWindow::Blackman), RATE, None).unwrap();
    let shared = analyzer.shared();
    let block = sine(BIN, 0.5, WINDOW, 2, 1.0);
    let none = MemoryOperations::default();
    assert_eq!(
        measure_memory_operations(|| analyzer.analyze(&block, 2, RATE, 0)),
        none
    );
    let mut snapshot = read(&shared);
    assert_eq!(snapshot.sequence, 2);
    assert_eq!(
        measure_memory_operations(|| assert!(shared.read_into(&mut snapshot))),
        none
    );
    assert_eq!(measure_memory_operations(|| analyzer.reset()), none);
}

#[test]
fn readers_never_see_the_bins_of_two_analyses_mixed() {
    let shared = Arc::new(SpectrumShared::new(128, 0..65, None));
    let gate = Arc::new(std::sync::Barrier::new(2));
    let writer = {
        let shared = Arc::clone(&shared);
        let gate = Arc::clone(&gate);
        std::thread::spawn(move || {
            let mut bins = vec![0.0; 65];
            gate.wait();
            for analysis in 1..=20_000_u64 {
                bins.fill(analysis as f32);
                shared.publish(&bins, &bins, RATE, analysis * 64, analysis as f32);
            }
        })
    };
    let mut snapshot = SpectrumSnapshot::default();
    let mut consistent = 0;
    gate.wait();
    loop {
        // Always validate a final publication, even when the writer finishes
        // within one reader timeslice or continually overtakes its reads.
        let finished = writer.is_finished();
        if shared.read_into(&mut snapshot) {
            let expected = snapshot.sequence as f32;
            assert!(
                snapshot.magnitudes.iter().all(|bin| *bin == expected),
                "torn read at analysis {}",
                snapshot.sequence
            );
            assert!(snapshot.phases.iter().all(|phase| *phase == expected));
            assert_eq!(snapshot.rms, expected);
            assert_eq!(snapshot.dsp_sample, snapshot.sequence * 64);
            consistent += 1;
        }
        if finished {
            break;
        }
    }
    writer.join().unwrap();
    assert!(shared.read_into(&mut snapshot));
    assert_eq!(snapshot.sequence, 20_000);
    assert!(consistent > 0);
}

#[test]
fn an_empty_snapshot_reads_as_silence() {
    let snapshot = SpectrumSnapshot::default();
    assert_eq!(snapshot.peak(), None);
    assert_eq!(snapshot.bin_width_hz(), 0.0);
    assert_eq!(snapshot.magnitude_at(440.0), 0.0);
    assert_eq!(snapshot.centroid_hz(), 0.0);
    let snapshot = SpectrumSnapshot {
        magnitudes: vec![0.0, 1.0, 0.0],
        sample_rate: 8,
        window_size: 4,
        ..Default::default()
    };
    assert_eq!(snapshot.bin_width_hz(), 2.0);
    assert_eq!(snapshot.peak(), Some((2.0, 1.0)));
    assert_eq!(snapshot.magnitude_at(-1.0), 0.0);
    assert_eq!(snapshot.magnitude_at(f32::NAN), 0.0);
    assert_eq!(snapshot.magnitude_at(2.9), 1.0);
    assert_eq!(snapshot.magnitude_at(100.0), 0.0);
    assert_eq!(snapshot.centroid_hz(), 2.0);
}

#[test]
fn selected_bins_keep_frequency_phase_and_weighted_centroid() {
    let options = SpectrumOptions {
        window: SpectrumWindow::Rectangular,
        window_size: WINDOW,
        hop_size: WINDOW,
        min_hz: bin_hz(7),
        max_hz: Some(bin_hz(25)),
    };
    let mut analyzer = SpectrumAnalyzer::new(&options, RATE, None).unwrap();
    let samples: Vec<_> = (0..WINDOW)
        .map(|frame| {
            let phase = 2.0 * PI * frame as f32 / WINDOW as f32;
            0.25 * (8.0 * phase + 0.3).cos() + 0.75 * (24.0 * phase - 1.0).cos()
        })
        .collect();
    feed(&mut analyzer, &samples, 1, 300);
    let snapshot = read(&analyzer.shared());
    assert_eq!(snapshot.first_bin, 7);
    assert_eq!(snapshot.magnitudes.len(), 19);
    assert_eq!(snapshot.phases.len(), 19);
    assert_eq!(snapshot.bin_hz(1), bin_hz(8));
    assert_eq!(snapshot.peak().unwrap().0, bin_hz(24));
    assert!((snapshot.magnitude_at(bin_hz(8)) - 0.25).abs() < 1e-5);
    assert!((snapshot.phases[1] - 0.3).abs() < 1e-5);
    assert!((snapshot.phases[17] + 1.0).abs() < 1e-5);
    assert!((snapshot.centroid_hz() - bin_hz(20)).abs() < 0.01);
    assert_eq!(snapshot.magnitude_at(bin_hz(6)), 0.0);
    assert_eq!(snapshot.magnitude_at(bin_hz(26)), 0.0);
    assert_eq!(snapshot.dsp_sample, 300 + WINDOW as u64);
}

#[test]
fn single_dc_and_nyquist_bins_keep_edge_scaling() {
    for bin in [0, WINDOW / 2] {
        let options = SpectrumOptions {
            window: SpectrumWindow::Rectangular,
            window_size: WINDOW,
            hop_size: WINDOW,
            min_hz: bin_hz(bin),
            max_hz: Some(bin_hz(bin)),
        };
        let mut analyzer = SpectrumAnalyzer::new(&options, RATE, None).unwrap();
        let samples: Vec<_> = (0..WINDOW)
            .map(|frame| {
                if bin == 0 || frame % 2 == 0 {
                    0.25
                } else {
                    -0.25
                }
            })
            .collect();
        feed(&mut analyzer, &samples, 1, 0);
        let snapshot = read(&analyzer.shared());
        assert_eq!(snapshot.magnitudes, [0.25]);
        assert_eq!(snapshot.phases, [0.0]);
        assert_eq!(snapshot.first_bin, bin);
        assert_eq!(snapshot.centroid_hz(), bin_hz(bin));
    }
}

#[test]
fn invalid_or_unresolvable_frequency_ranges_are_rejected() {
    for (min_hz, max_hz) in [
        (-1.0, None),
        (f32::NAN, None),
        (f32::INFINITY, None),
        (0.0, Some(f32::NAN)),
        (0.0, Some(f32::INFINITY)),
        (100.0, Some(99.0)),
        (0.0, Some(24_001.0)),
        (1.0, Some(2.0)),
        (24_001.0, None),
    ] {
        let options = SpectrumOptions {
            min_hz,
            max_hz,
            ..Default::default()
        };
        assert!(matches!(
            SpectrumAnalyzer::new(&options, RATE, None),
            Err(AudioError::InvalidParameter {
                name: "frequency_range",
                ..
            })
        ));
    }
}
