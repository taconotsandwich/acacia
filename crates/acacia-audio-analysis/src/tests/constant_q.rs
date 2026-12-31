use super::*;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

const RATE: u32 = 48_000;

fn tone(hz: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|frame| (0.5 * (std::f64::consts::TAU * hz * frame as f64 / f64::from(RATE) + 0.3).cos()) as f32)
        .collect()
}

#[test]
fn logarithmic_bands_resolve_notes_with_correct_amplitude_and_phase() {
    for band in [0, 12, 36, 60, 83] {
        let options = AudioConstantQOptions::default();
        let hz = f64::from(options.min_hz) * 2.0_f64.powf(band as f64 / options.bands_per_octave as f64);
        let mut analyzer = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
        let samples = tone(hz, 16384);
        analyzer.analyze(&samples, 1, RATE, 200);
        let mut snapshot = AudioConstantQSnapshot::default();
        assert!(analyzer.shared.read_into(&mut snapshot));
        assert_eq!(snapshot.peak().unwrap().0, snapshot.band_hz(band));
        assert!(
            (snapshot.magnitudes[band] - 0.5).abs() < 0.001,
            "band {band}: {}",
            snapshot.magnitudes[band]
        );
        let expected = std::f64::consts::TAU * hz * (samples.len() - 1) as f64 / f64::from(RATE) + 0.3;
        let error = f64::from(snapshot.phases[band]) - expected;
        assert!(
            error.sin().abs() < 0.005 && error.cos() > 0.99,
            "band {band} phase error {error}"
        );
        assert_eq!(snapshot.sequence, 16);
        assert_eq!(snapshot.dsp_sample, samples.len() as u64 + 200);
        assert_eq!(snapshot.window_size, analyzer.ring.len());
    }
}

#[test]
fn windows_are_frequency_dependent_and_bounded_before_allocation() {
    let options = AudioConstantQOptions::default();
    let analyzer = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
    assert!(
        analyzer
            .kernels
            .windows(2)
            .all(|pair| pair[0].0.len() >= pair[1].0.len())
    );
    assert!(analyzer.kernels[0].0.len().abs_diff(2 * analyzer.kernels[12].0.len()) <= 1);
    for options in [
        AudioConstantQOptions {
            min_hz: f32::NAN,
            ..options.clone()
        },
        AudioConstantQOptions {
            min_hz: 0.0,
            ..options.clone()
        },
        AudioConstantQOptions {
            min_hz: 24000.0,
            ..options.clone()
        },
        AudioConstantQOptions {
            min_hz: 0.1,
            ..options.clone()
        },
        AudioConstantQOptions {
            bands: 0,
            ..options.clone()
        },
        AudioConstantQOptions {
            bands: 257,
            ..options.clone()
        },
        AudioConstantQOptions {
            bands_per_octave: 0,
            ..options.clone()
        },
        AudioConstantQOptions {
            hop_size: 0,
            ..options.clone()
        },
        AudioConstantQOptions {
            hop_size: 65537,
            ..options.clone()
        },
        AudioConstantQOptions {
            min_hz: 120.0,
            bands: 256,
            bands_per_octave: 96,
            ..options.clone()
        },
    ] {
        assert!(ConstantQAnalyzer::new(&options, RATE, None).is_err(), "{options:?}");
    }
}

#[test]
fn rendering_reading_and_reset_use_no_allocations() {
    let mut analyzer = ConstantQAnalyzer::new(&AudioConstantQOptions::default(), RATE, None).unwrap();
    let samples = tone(440.0, 16384);
    let none = MemoryOperations::default();
    assert_eq!(
        measure_memory_operations(|| analyzer.analyze(&samples, 1, RATE, 0)),
        none
    );
    let mut snapshot = AudioConstantQSnapshot::default();
    assert!(analyzer.shared.read_into(&mut snapshot));
    assert_eq!(
        measure_memory_operations(|| assert!(analyzer.shared.read_into(&mut snapshot))),
        none
    );
    assert_eq!(measure_memory_operations(|| analyzer.reset()), none);
    analyzer.analyze(&[0.0; 1024], 1, RATE, 16384);
    assert!(analyzer.shared.read_into(&mut snapshot));
    assert!(snapshot.magnitudes.iter().all(|value| *value == 0.0));
    assert!(snapshot.phases.iter().all(|value| *value == 0.0));
    assert_eq!(snapshot.sequence, 17);
}

#[test]
fn chunking_and_stereo_downmix_preserve_the_result() {
    let options = AudioConstantQOptions {
        bands: 24,
        ..Default::default()
    };
    let mut whole = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
    let mut chunked = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
    let samples = tone(110.0, 16384);
    whole.analyze(&samples, 1, RATE, 0);
    let stereo: Vec<_> = samples.iter().flat_map(|sample| [*sample, *sample]).collect();
    for (block, samples) in stereo.chunks(258).enumerate() {
        chunked.analyze(samples, 2, RATE, (block * 129) as u64);
    }
    let (mut a, mut b) = (AudioConstantQSnapshot::default(), AudioConstantQSnapshot::default());
    assert!(whole.shared.read_into(&mut a));
    assert!(chunked.shared.read_into(&mut b));
    assert_eq!(a, b);
}

#[test]
fn concurrent_readers_keep_phase_and_magnitude_from_one_publication() {
    let shared = Arc::new(ConstantQShared::new(
        &AudioConstantQOptions {
            bands: 24,
            ..Default::default()
        },
        RATE,
        4096,
        None,
    ));
    let writer = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            for sequence in 1..=20_000 {
                shared.publish(&[sequence as f32; 24], &[-(sequence as f32); 24], sequence * 64);
            }
        })
    };
    let mut snapshot = AudioConstantQSnapshot::default();
    while !writer.is_finished() {
        if shared.read_into(&mut snapshot) {
            assert!(
                snapshot
                    .magnitudes
                    .iter()
                    .all(|value| *value == snapshot.sequence as f32)
            );
            assert!(
                snapshot
                    .phases
                    .iter()
                    .all(|value| *value == -(snapshot.sequence as f32))
            );
            assert_eq!(snapshot.dsp_sample, snapshot.sequence * 64);
        }
    }
    writer.join().unwrap();
    assert!(shared.read_into(&mut snapshot));
    assert_eq!(snapshot.sequence, 20_000);
    assert_eq!(snapshot.magnitudes, vec![20_000.0; 24]);
    assert_eq!(snapshot.phases, vec![-20_000.0; 24]);
}

#[test]
fn a_restored_tap_continues_from_the_saved_window() {
    let options = AudioConstantQOptions {
        min_hz: 220.0,
        bands: 24,
        hop_size: 79,
        ..Default::default()
    };
    let mut original = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
    original.analyze(&tone(440.0, 3211), 1, RATE, 0);
    let mut bytes = Vec::new();
    assert_eq!(original.write_snapshot(&mut bytes).unwrap(), bytes.len());
    let mut restored = ConstantQAnalyzer::new(&options, RATE, None).unwrap();
    restored.restore_snapshot(&bytes).unwrap();
    let more = tone(440.0, 373);
    original.analyze(&more, 1, RATE, 3211);
    restored.analyze(&more, 1, RATE, 3211);
    let mut expected = AudioConstantQSnapshot::default();
    let mut actual = AudioConstantQSnapshot::default();
    assert!(original.shared.read_into(&mut expected));
    assert!(restored.shared.read_into(&mut actual));
    assert_eq!(actual, expected);
    assert_eq!(actual.sequence, (3211 + 373) / 79);
}
