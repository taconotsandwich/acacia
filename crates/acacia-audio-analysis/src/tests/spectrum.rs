use super::*;

#[test]
fn windows_taper_to_their_edge_value_and_peak_at_the_center() {
    let size = 1024;
    for (window, edge) in [
        (AudioSpectrumWindow::Rectangular, 1.0),
        (AudioSpectrumWindow::Hann, 0.0),
        (AudioSpectrumWindow::Hamming, 0.08),
        (AudioSpectrumWindow::Blackman, 0.0),
        (AudioSpectrumWindow::Triangle, 1.0 / 513.0),
        (AudioSpectrumWindow::BlackmanHarris, 0.00006),
    ] {
        let first = window.weight(0, size);
        let center = window.weight(size / 2, size);
        assert!((first - edge).abs() < 1e-6, "{window:?} edge {first}");
        assert!((center - 1.0).abs() < 1e-6, "{window:?} center {center}");
    }
}

#[test]
fn the_centroid_is_the_magnitude_weighted_mean_bin_frequency() {
    // Bins 2, 3 and 4 of a 100-point transform at 1 kHz: 20, 30 and 40 Hz.
    let snapshot = AudioSpectrumSnapshot {
        magnitudes: vec![1.0, 0.0, 3.0],
        first_bin: 2,
        sample_rate: 1000,
        window_size: 100,
        ..Default::default()
    };
    assert_eq!(snapshot.centroid_hz(), 35.0);
    assert_eq!(AudioSpectrumSnapshot::default().centroid_hz(), 0.0);
}

#[test]
fn channels_are_averaged_before_the_transform() {
    let options = AudioSpectrumOptions {
        window_size: 256,
        hop_size: 256,
        ..Default::default()
    };
    let mono: Vec<f32> = (0..256).map(|index| 0.4 * (index as f32 * 0.37).sin()).collect();
    let stereo: Vec<f32> = mono.iter().flat_map(|sample| [*sample, *sample]).collect();
    let mut one = SpectrumAnalyzer::new(&options, 48000, None).unwrap();
    let mut two = SpectrumAnalyzer::new(&options, 48000, None).unwrap();
    one.analyze(&mono, 1, 48000, 0);
    two.analyze(&stereo, 2, 48000, 0);
    let mut expected = AudioSpectrumSnapshot::default();
    let mut actual = AudioSpectrumSnapshot::default();
    assert!(one.shared.read_into(&mut expected));
    assert!(two.shared.read_into(&mut actual));
    assert!(expected.rms > 0.0);
    assert_eq!(actual, expected);
}
