use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn speaker_directions_select_their_channel_and_never_lfe() {
    for layout in [
        AudioSpeakerLayout::surround_5_1(),
        AudioSpeakerLayout::surround_7_1_4(),
        AudioSpeakerLayout::new(AudioSpeaker::ALL.to_vec()).unwrap(),
    ] {
        let panner = SpeakerPanner::new(&layout, &acacia_audio_core::AudioMemory::default()).unwrap();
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
    let lfe = SpeakerPanner::new(
        &AudioSpeakerLayout::new(vec![AudioSpeaker::LowFrequency]).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert_eq!(lfe.gains(Vec3::Z), [0.0; 18]);
}

#[test]
fn panning_keeps_unit_power_and_reconstructs_directions_inside_the_speaker_hull() {
    for layout in [
        AudioSpeakerLayout::surround_5_1(),
        AudioSpeakerLayout::surround_7_1_4(),
        AudioSpeakerLayout::new(AudioSpeaker::ALL.to_vec()).unwrap(),
    ] {
        let panner = SpeakerPanner::new(&layout, &acacia_audio_core::AudioMemory::default()).unwrap();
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
    let layout = AudioSpeakerLayout::new(AudioSpeaker::ALL.to_vec()).unwrap();
    let reversed = AudioSpeakerLayout::new(AudioSpeaker::ALL.iter().copied().rev().collect()).unwrap();
    let original = SpeakerPanner::new(&layout, &acacia_audio_core::AudioMemory::default()).unwrap();
    let reordered = SpeakerPanner::new(&reversed, &acacia_audio_core::AudioMemory::default()).unwrap();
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
        AudioSpeakerLayout::mono(),
        AudioSpeakerLayout::new(vec![AudioSpeaker::TopFrontLeft, AudioSpeaker::TopFrontRight]).unwrap(),
        AudioSpeakerLayout::new(vec![AudioSpeaker::FrontCenter, AudioSpeaker::BackCenter]).unwrap(),
    ];
    for layout in layouts {
        let panner = SpeakerPanner::new(&layout, &acacia_audio_core::AudioMemory::default()).unwrap();
        for direction in [Vec3::ZERO, Vec3::Y, Vec3::NEG_Y, Vec3::NEG_Z, Vec3::X] {
            let gains = panner.gains(direction);
            assert!(gains.iter().all(|gain| gain.is_finite() && *gain >= 0.0));
            assert!((gains.iter().map(|gain| gain * gain).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}

#[test]
fn panner_preparation_admits_buffers_before_allocation_and_cleans_partial_failure() {
    use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
    let layout = AudioSpeakerLayout::new(AudioSpeaker::ALL.to_vec()).unwrap();
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(SpeakerPanner::new(&layout, &memory));
    });
    assert!(matches!(result.unwrap(), Err(AudioError::MemoryBudget { .. })));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let panner = SpeakerPanner::new(&layout, &memory).unwrap();
    let peak = memory.usage(None).peak_bytes;
    assert!(peak > memory.usage(None).reserved_bytes);
    drop(panner);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for limit in [peak / 4, peak / 2, peak - 1] {
        memory.set_limit(Some(AudioMemoryCategory::Dsp), limit).unwrap();
        assert!(matches!(
            SpeakerPanner::new(&layout, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    drop(SpeakerPanner::new(&layout, &memory).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn panner_retains_its_budget_and_refused_replacement_preserves_direction_gains() {
    use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
    let layout = AudioSpeakerLayout::surround_7_1_4();
    let memory = AudioMemory::default();
    let panner = SpeakerPanner::new(&layout, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), retained).unwrap();
    let direction = Vec3::new(0.5, 0.7, 0.5).normalize();
    let expected = panner.gains(direction);
    assert!(matches!(
        SpeakerPanner::new(&layout, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    let observer = memory.clone();
    drop(memory);
    let operations = measure_memory_operations(|| assert_eq!(panner.gains(direction), expected));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(panner);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn speaker_output_admission_accounts_for_temporary_matrices_and_releases_them() {
    use crate::spatial::speaker_output::SpeakerOutput;
    use acacia_audio_core::{AudioError, AudioMemory};
    let memory = AudioMemory::default();
    let layout = AudioSpeakerLayout::mono();
    let output = SpeakerOutput::new(&layout, &memory).unwrap().unwrap();
    let usage = memory.usage(None);
    assert!(usage.peak_bytes > usage.reserved_bytes);
    assert!(usage.reserved_bytes > 0);
    assert_eq!(output.stereo(&[0.25]), [0.25; 2]);
    drop(output);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, usage.peak_bytes - 1).unwrap();
    assert!(matches!(
        SpeakerOutput::new(&layout, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let discrete = AudioSpeakerLayout::discrete(64).unwrap();
    memory.set_limit(None, 0).unwrap();
    assert!(SpeakerOutput::new(&discrete, &memory).unwrap().is_none());
}

#[test]
fn speaker_output_pan_lowers_only_the_side_it_moves_away_from() {
    use crate::spatial::speaker_output::SpeakerOutput;
    use acacia_audio_core::AudioMemory;
    let output = SpeakerOutput::new(&AudioSpeakerLayout::stereo(), &AudioMemory::default())
        .unwrap()
        .unwrap();
    assert_eq!(output.pan_gain(0, 0.25), 0.75);
    assert_eq!(output.pan_gain(0, -0.25), 1.0);
    assert_eq!(output.pan_gain(1, -0.25), 0.75);
    assert_eq!(output.pan_gain(1, 0.25), 1.0);
}
