use crate::spatial::hrtf::{HrtfDataset, HrtfMeasurement, HrtfSpatializer, MeasuredHrtf};
use std::sync::Arc;

fn response(azimuth: f32) -> HrtfMeasurement {
    HrtfMeasurement {
        azimuth,
        elevation: 0.0,
        left: vec![0.0, 0.5, -0.25, 0.0],
        right: vec![1.0, 0.0, 0.25, 0.0],
    }
}

#[test]
fn exact_measurement_is_reproduced_and_reset_removes_its_history() {
    let measurement = response(0.5);
    let dataset = HrtfDataset::new(
        48_000,
        std::slice::from_ref(&measurement),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut renderer = MeasuredHrtf::new(dataset).unwrap();
    renderer.set_direction(0.5, 0.0);
    for frame in 0..4 {
        assert_eq!(
            renderer.process(if frame == 0 { [1.0; 2] } else { [0.0; 2] }),
            [measurement.left[frame], measurement.right[frame]]
        );
    }
    renderer.process([1.0; 2]);
    renderer.reset();
    renderer.set_direction(0.5, 0.0);
    for _ in 0..4 {
        assert_eq!(renderer.process([0.0; 2]), [0.0; 2]);
    }
}

#[test]
fn dataset_rejects_invalid_measurements_before_rendering() {
    assert!(HrtfDataset::new(0, &[response(0.0)], &acacia_audio_core::AudioMemory::default()).is_err());
    assert!(HrtfDataset::new(48_000, &[], &acacia_audio_core::AudioMemory::default()).is_err());
    assert!(
        HrtfDataset::new(
            48_000,
            &[response(f32::NAN)],
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    let mut invalid = response(0.0);
    invalid.left.push(f32::INFINITY);
    assert!(HrtfDataset::new(48_000, &[invalid], &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn kemar_retains_measured_elevation_and_front_back_differences() {
    let dataset = HrtfDataset::kemar(44_100, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(dataset.measurement_count() >= 700);
    let render = |azimuth, elevation| {
        let mut renderer = MeasuredHrtf::new(Arc::clone(&dataset)).unwrap();
        renderer.set_direction(azimuth, elevation);
        (0..128)
            .map(|frame| renderer.process(if frame == 0 { [1.0; 2] } else { [0.0; 2] }))
            .collect::<Vec<_>>()
    };
    let front = render(0.0, 0.0);
    let back = render(std::f32::consts::PI, 0.0);
    let elevated = render(0.0, 40.0_f32.to_radians());
    let difference = |other: &[[f32; 2]]| front.iter().zip(other).map(|(a, b)| (a[0] - b[0]).powi(2)).sum::<f32>();
    assert!(difference(&back) > 0.01);
    assert!(difference(&elevated) > 0.01);
}

#[test]
fn preparation_preserves_impulse_duration_and_integrated_gain_across_rates() {
    let mut measured = response(0.0);
    measured.left = vec![0.0; 128];
    measured.left[48] = 1.0;
    measured.right = measured.left.clone();
    let source = HrtfDataset::new(48_000, &[measured], &acacia_audio_core::AudioMemory::default()).unwrap();
    for rate in [32_000, 44_100, 48_000, 96_000] {
        let dataset = source
            .resampled(rate, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        let mut renderer = MeasuredHrtf::new(dataset).unwrap();
        renderer.set_direction(0.0, 0.0);
        let output: Vec<_> = (0..=renderer.tail_frames())
            .map(|frame| renderer.process(if frame == 0 { [1.0; 2] } else { [0.0; 2] })[0])
            .collect();
        assert!((output.iter().sum::<f32>() - 1.0).abs() < 0.03);
        let peak = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        assert!((peak as f64 / f64::from(rate) - 0.001).abs() <= 1.0 / f64::from(rate));
    }
}

#[test]
fn kemar_front_impulse_reaches_both_ears_alike_within_unit_range() {
    let dataset = HrtfDataset::kemar(44_100, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut renderer = MeasuredHrtf::new(dataset).unwrap();
    renderer.set_direction(0.0, 0.0);
    let response: Vec<_> = (0..=renderer.tail_frames())
        .map(|frame| renderer.process(if frame == 0 { [1.0; 2] } else { [0.0; 2] }))
        .collect();
    assert!(response.iter().flatten().all(|sample| sample.abs() <= 1.0));
    let energy = |ear: usize| response.iter().map(|pair| pair[ear].powi(2)).sum::<f32>();
    let ratio = energy(0) / energy(1);
    assert!((ratio - 1.0).abs() < 0.1, "left to right energy {ratio}");
}
