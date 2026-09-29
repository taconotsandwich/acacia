use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn speaker_directions_select_their_channel_and_never_lfe() {
    for layout in [
        SpeakerLayout::surround_5_1(),
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::new(Speaker::ALL.to_vec()).unwrap(),
    ] {
        let panner = SpeakerPanner::new(&layout);
        for point in &panner.points {
            let gains = panner.gains(point.direction);
            for (channel, gain) in gains.into_iter().enumerate() {
                let expected = if channel == point.channel { 1.0 } else { 0.0 };
                assert!(
                    (gain - expected).abs() < 1e-4,
                    "{layout:?} channel={} gains={gains:?}",
                    point.channel
                );
            }
        }
    }
    let lfe = SpeakerPanner::new(&SpeakerLayout::new(vec![Speaker::LowFrequency]).unwrap());
    assert_eq!(lfe.gains(Vec3::Z), [0.0; 18]);
}

#[test]
fn panning_keeps_unit_power_and_reconstructs_directions_inside_the_speaker_hull() {
    for layout in [
        SpeakerLayout::surround_5_1(),
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::new(Speaker::ALL.to_vec()).unwrap(),
    ] {
        let panner = SpeakerPanner::new(&layout);
        let height = layout.channels() > 6;
        for elevation in if height {
            vec![0.0_f32, 10.0, 30.0, 60.0, 90.0]
        } else {
            vec![0.0]
        } {
            for azimuth in (0..360).step_by(5) {
                let (azimuth, elevation) = ((azimuth as f32).to_radians(), elevation.to_radians());
                let direction = Vec3::new(
                    azimuth.sin() * elevation.cos(),
                    elevation.sin(),
                    azimuth.cos() * elevation.cos(),
                );
                let gains = panner.gains(direction);
                assert!((gains.iter().map(|gain| gain * gain).sum::<f32>() - 1.0).abs() < 1e-5);
                let reconstructed = panner
                    .points
                    .iter()
                    .map(|point| point.direction * gains[point.channel])
                    .sum::<Vec3>()
                    .normalize();
                assert!(
                    reconstructed.distance(direction) < 1e-4,
                    "{layout:?} direction={direction:?} reconstructed={reconstructed:?}"
                );
                assert_eq!(gains[3], 0.0);
            }
        }
    }
}

#[test]
fn reordering_speakers_preserves_panning_without_callback_allocations() {
    let layout = SpeakerLayout::new(Speaker::ALL.to_vec()).unwrap();
    let reversed = SpeakerLayout::new(Speaker::ALL.into_iter().rev().collect()).unwrap();
    let original = SpeakerPanner::new(&layout);
    let reordered = SpeakerPanner::new(&reversed);
    let operations = measure_memory_operations(|| {
        for step in 0..100 {
            let angle = step as f32 * 0.13;
            let direction = Vec3::new(angle.sin(), 0.5, angle.cos()).normalize();
            let a = original.gains(direction);
            let b = reordered.gains(direction);
            for channel in 0..18 {
                assert_eq!(a[channel], b[17 - channel]);
            }
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn sparse_layouts_and_outside_directions_stay_finite_and_normalized() {
    let layouts = [
        SpeakerLayout::mono(),
        SpeakerLayout::new(vec![Speaker::TopFrontLeft, Speaker::TopFrontRight]).unwrap(),
        SpeakerLayout::new(vec![Speaker::FrontCenter, Speaker::BackCenter]).unwrap(),
    ];
    for layout in layouts {
        let panner = SpeakerPanner::new(&layout);
        for direction in [Vec3::ZERO, Vec3::Y, Vec3::NEG_Y, Vec3::NEG_Z, Vec3::X] {
            let gains = panner.gains(direction);
            assert!(gains.iter().all(|gain| gain.is_finite() && *gain >= 0.0));
            assert!((gains.iter().map(|gain| gain * gain).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}
