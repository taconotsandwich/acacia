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
fn occlusion_filters_the_last_supported_channel_and_keeps_histories_independent() {
    let mut filter = OcclusionFilter::default();
    filter.configure(
        OcclusionParams {
            occlusion: 1.0,
            obstruction: 0.0,
        },
        48_000,
    );
    let memory = crate::test_allocation::measure_memory_operations(|| {
        for frame in 0..300 {
            let input = if frame == 0 { 1.0 } else { 0.0 };
            let first = filter.process(input, 0);
            let last = filter.process(input, crate::MAX_AUDIO_CHANNELS - 1);
            assert_eq!(first, last);
            assert_eq!(filter.process(0.0, 1), 0.0);
            if frame == 1 {
                assert!(last > 0.0);
            }
        }
        filter.reset();
        assert_eq!(filter.process(0.0, crate::MAX_AUDIO_CHANNELS - 1), 0.0);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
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
    use crate::spatial::hrtf::{HrtfDataset, MeasuredHrtf};
    use crate::test_allocation::{MemoryOperations, measure_memory_operations};
    use crate::{
        AudioCommand, AudioConfig, MixerEngine, SpatialParams, Spatializer, VoiceId, VoiceSource,
        VoiceStart,
    };
    use std::sync::Arc;

    #[test]
    fn far_ear_arrives_later_and_direction_reversal_swaps_ears() {
        let mut right =
            MeasuredHrtf::new(HrtfDataset::kemar(48000, &crate::AudioMemory::default()).unwrap())
                .unwrap();
        let mut left =
            MeasuredHrtf::new(HrtfDataset::kemar(48000, &crate::AudioMemory::default()).unwrap())
                .unwrap();
        right.set_direction(std::f32::consts::FRAC_PI_2, 0.0);
        left.set_direction(-std::f32::consts::FRAC_PI_2, 0.0);
        let mut peaks = [(0.0_f32, 0); 2];
        for frame in 0..160 {
            let input = if frame == 0 { [1.0; 2] } else { [0.0; 2] };
            let a = right.process(input);
            let b = left.process(input);
            assert!((a[0] - b[1]).abs() < 1e-6 && (a[1] - b[0]).abs() < 1e-6);
            for ear in 0..2 {
                if a[ear].abs() > peaks[ear].0 {
                    peaks[ear] = (a[ear].abs(), frame);
                }
            }
        }
        assert!(peaks[0].1 > peaks[1].1 + 20);
        assert!(peaks[1].0 > peaks[0].0);
    }

    fn ear_energy(frequency: f32) -> [f32; 2] {
        let mut renderer =
            MeasuredHrtf::new(HrtfDataset::kemar(48000, &crate::AudioMemory::default()).unwrap())
                .unwrap();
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
        // The compact measurement includes the torso and pinna response;
        // test frequency-dependent head shadow, not the former sphere model.
        assert!(high[1] / high[0] > 10.0 * low[1] / low[0]);
    }

    #[test]
    fn hrtf_tail_survives_callback_boundaries_without_allocating() {
        let config = AudioConfig {
            buffer_size: 8,
            spatializer: Spatializer::Hrtf,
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
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[left, _]| left.abs())
                    .sum::<f32>();
            }
        });
        assert_eq!(operations, MemoryOperations::default());
        assert!(far_energy > 0.01);
        assert!(engine.active_voices.is_empty());
    }
}
