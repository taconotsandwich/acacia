use crate::spatial::{
    cone::DirectionalCone,
    hrtf::{HrtfSpatializer, PanningSpatializer},
    occlusion::{OcclusionFilter, OcclusionParams},
};
use glam::Vec3;

#[test]
fn cone_interpolates_between_inner_and_outer_angles() {
    let cone = DirectionalCone {
        forward: Vec3::Z,
        inner_angle: 60.0,
        outer_angle: 120.0,
        outer_gain: 0.2,
    };
    assert_eq!(cone.gain(Vec3::Z), 1.0);
    assert_eq!(cone.gain(Vec3::NEG_Z), 0.2);
    assert!((cone.gain(Vec3::new(1.0, 0.0, 1.0)) - 0.6).abs() < 1e-5);
    assert_eq!(cone.gain(Vec3::ZERO), 1.0);
}

fn filtered_energy(frequency: f32, params: OcclusionParams) -> f32 {
    let mut filter = OcclusionFilter::default();
    filter.configure(params, 48000);
    let mut sum = 0.0;
    for frame in 0..8192 {
        let input = (std::f32::consts::TAU * frequency * frame as f32 / 48000.0).sin();
        let output = filter.process(input, 0);
        if frame >= 2048 {
            sum += output * output;
        }
    }
    sum
}

#[test]
fn occlusion_removes_high_frequencies_and_obstruction_is_less_severe() {
    let occluded = OcclusionParams {
        occlusion: 1.0,
        obstruction: 0.0,
    };
    let obstructed = OcclusionParams {
        occlusion: 0.0,
        obstruction: 1.0,
    };
    let low = filtered_energy(100.0, occluded);
    let high = filtered_energy(8000.0, occluded);
    assert!(high < low * 0.02);
    assert!(filtered_energy(8000.0, obstructed) > high * 8.0);
    let clear = filtered_energy(8000.0, OcclusionParams::default());
    assert!(clear > high * 100.0);
}

#[test]
fn panning_renderer_keeps_center_power_and_left_right_orientation() {
    let mut renderer = PanningSpatializer::default();
    let center = renderer.process([1.0; 2]);
    assert!((center[0].powi(2) + center[1].powi(2) - 1.0).abs() < 1e-6);
    renderer.set_direction(std::f32::consts::FRAC_PI_2, 0.0);
    let right = renderer.process([1.0; 2]);
    assert!(right[0].abs() < 1e-6 && right[1] > 0.99);
}

#[cfg(feature = "hrtf")]
mod hrtf {
    use super::*;
    use crate::spatial::hrtf::StructuralHrtf;
    use crate::test_allocation::{measure_memory_operations, MemoryOperations};
    use crate::{
        AudioCommand, AudioConfig, MixerEngine, SpatialParams, Spatializer, VoiceId, VoiceSource,
        VoiceStart,
    };
    use std::sync::Arc;

    #[test]
    fn far_ear_arrives_later_and_direction_reversal_swaps_ears() {
        let mut right = StructuralHrtf::new(48000);
        let mut left = StructuralHrtf::new(48000);
        right.set_direction(std::f32::consts::FRAC_PI_2, 0.0);
        left.set_direction(-std::f32::consts::FRAC_PI_2, 0.0);
        let mut first_far = None;
        let mut first_near = None;
        for frame in 0..64 {
            let input = if frame == 0 { [1.0; 2] } else { [0.0; 2] };
            let a = right.process(input);
            let b = left.process(input);
            assert!((a[0] - b[1]).abs() < 1e-6 && (a[1] - b[0]).abs() < 1e-6);
            if a[0].abs() > 1e-5 && first_far.is_none() {
                first_far = Some(frame);
            }
            if a[1].abs() > 1e-5 && first_near.is_none() {
                first_near = Some(frame);
            }
        }
        assert_eq!(first_near, Some(0));
        assert!((30..=32).contains(&first_far.unwrap()));
    }

    fn ear_energy(frequency: f32) -> [f32; 2] {
        let mut renderer = StructuralHrtf::new(48000);
        renderer.set_direction(std::f32::consts::FRAC_PI_2, 0.0);
        let mut energy = [0.0; 2];
        for frame in 0..8192 {
            let input = (std::f32::consts::TAU * frequency * frame as f32 / 48000.0).sin();
            let output = renderer.process([input; 2]);
            if frame >= 2048 {
                for ear in 0..2 {
                    energy[ear] += output[ear].powi(2);
                }
            }
        }
        energy
    }

    #[test]
    fn head_shadow_attenuates_far_ear_high_frequencies() {
        let low = ear_energy(100.0);
        let high = ear_energy(6000.0);
        assert!(low[1] / low[0] < 1.5);
        assert!(high[1] / high[0] > 16.0);
    }

    #[test]
    fn hrtf_tail_survives_callback_boundaries_without_allocating() {
        let config = AudioConfig {
            buffer_size: 8,
            spatializer: Spatializer::StructuralHrtf,
            ..Default::default()
        };
        let mut engine = MixerEngine::new_from_config(&config);
        engine
            .apply_command(AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: Arc::from([1.0]),
                clip_sample_rate: 48000,
                clip_channels: 1,
                start: VoiceStart {
                    spatial: Some(SpatialParams {
                        position: Vec3::NEG_X,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            })
            .unwrap();
        let mut output = [0.0; 16];
        let mut far_energy = 0.0;
        let operations = measure_memory_operations(|| {
            for _ in 0..24 {
                engine.render(&mut output, 8, 2, 48000);
                far_energy += output
                    .chunks_exact(2)
                    .map(|frame| frame[0].abs())
                    .sum::<f32>();
            }
        });
        assert_eq!(
            operations,
            MemoryOperations {
                allocations: 0,
                deallocations: 0
            }
        );
        assert!(far_energy > 0.01);
        assert!(engine.active_voices.is_empty());
    }
}
