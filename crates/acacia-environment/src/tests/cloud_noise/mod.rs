use crate::cloud_noise::{BASE_SIZE, DETAIL_SIZE, sample, volume};
use glam::Vec3;

#[test]
fn cloud_noise_tiles_in_all_axes_and_is_bounded() {
    for detail in [false, true] {
        for p in [
            Vec3::new(0.0, 0.25, 0.5),
            Vec3::new(-0.375, 0.625, 0.125),
            Vec3::new(0.125, 0.375, 0.875),
        ] {
            let value = sample(p, detail);
            for channel in value {
                assert!((0.0..=1.0).contains(&channel));
            }
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                for offset in [-2.0, -1.0, 1.0, 2.0] {
                    let repeated = sample(p + axis * offset, detail);
                    for (left, right) in value.into_iter().zip(repeated) {
                        assert!((left - right).abs() < 1e-5);
                    }
                }
            }
        }
    }
}

#[test]
fn cloud_noise_is_continuous_across_repeat_seams() {
    for detail in [false, true] {
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            let p = Vec3::new(0.25, 0.375, 0.625) * (Vec3::ONE - axis);
            let left = sample(p - axis * 0.00001, detail);
            let right = sample(p + axis * 0.00001, detail);
            for (left, right) in left.into_iter().zip(right) {
                assert!((left - right).abs() < 0.002);
            }
        }
    }
}

#[test]
fn cloud_noise_volumes_are_repeatable_and_have_distinct_bands() {
    assert_eq!((BASE_SIZE, DETAIL_SIZE), (128, 32));
    for detail in [false, true] {
        let bytes = volume(8, detail);
        assert_eq!(bytes, volume(8, detail));
        assert_eq!(bytes.len(), 8 * 8 * 8 * 4);
        let pixels = bytes.as_chunks::<4>().0;
        for channel in 0..if detail { 3 } else { 4 } {
            let low = pixels.iter().map(|p| p[channel]).min().unwrap();
            let high = pixels.iter().map(|p| p[channel]).max().unwrap();
            assert!(high - low > 32, "detail={detail}, channel={channel}");
        }
        assert!(pixels.iter().any(|p| p[1] != p[2]));
    }
}

#[test]
fn cloud_noise_samples_match_reference_hash() {
    let sample_base = sample(Vec3::new(0.125, 0.375, 0.625), false);
    let expected_base = [0.0, 0.418_178_63, 0.647_549_2, 0.672_423_24];
    for (actual, expected) in sample_base.into_iter().zip(expected_base) {
        assert!((actual - expected).abs() < 1e-5, "got {actual}, expected {expected}");
    }
}
