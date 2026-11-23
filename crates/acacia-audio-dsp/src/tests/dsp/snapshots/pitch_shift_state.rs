use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn save(effect: &PitchShift) -> Vec<u8> {
    let mut bytes = vec![0; effect.snapshot_size().unwrap()];
    let operations = measure_memory_operations(|| {
        assert_eq!(
            effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap(),
            bytes.len()
        );
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    bytes
}

fn signal(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|i| (i as f32 * 0.137).sin() * 0.4)
        .collect()
}

#[test]
fn pitch_snapshots_keep_dry_delay_phase_history_and_unity_transition() {
    for channels in [1, 2, 8] {
        for semitones in [-24.0, 0.0, 24.0, 7.13] {
            let mut original =
                PitchShift::new(channels, 48000, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            original.set_param(PitchShift::SEMITONES, semitones.into());
            original.set_param(PitchShift::MIX, 0.4.into());
            let frames = original.latency_frames() + 377;
            original.process(&mut signal(frames, channels), frames, channels, 48000, None);
            let bytes = save(&original);
            let mut restored =
                PitchShift::new(channels, 48000, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
            restored.set_param(PitchShift::SEMITONES, (-13.7).into());
            restored.process(
                &mut signal(frames + 173, channels),
                frames + 173,
                channels,
                48000,
                None,
            );
            restore(&mut restored, &bytes).unwrap();
            for (frames, shift) in [(37, 0.0f32), (2091, -13.7), (67, 24.0)] {
                original.set_param(PitchShift::SEMITONES, shift.into());
                restored.set_param(PitchShift::SEMITONES, shift.into());
                let mut expected = signal(frames, channels);
                let mut actual = expected.clone();
                let operations = measure_memory_operations(|| {
                    original.process(&mut expected, frames, channels, 48000, None);
                    restored.process(&mut actual, frames, channels, 48000, None);
                });
                assert_eq!(operations.allocations, 0);
                assert_eq!(operations.deallocations, 0);
                assert_eq!(actual, expected);
            }
            assert_eq!(save(&restored), save(&original));
        }
    }
}

#[test]
fn pitch_snapshot_rejects_corrupt_delay_and_parameters_without_changing_history() {
    let mut effect = PitchShift::new(2, 48000, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_param(PitchShift::SEMITONES, 3.7.into());
    effect.process(&mut signal(3719, 2), 3719, 2, 48000, None);
    let original = save(&effect);
    for fault in 0..7 {
        let mut state: PitchShiftState = snapshot::read(effect.kind(), &original).unwrap();
        match fault {
            0 => state.values[0] = f32::NAN,
            1 => state.values[0] = 25.0,
            2 => state.values[1] = -1.0,
            3 => state.channels = 1,
            4 => {
                state.dry.pop();
            }
            5 => state.dry[0] = f32::INFINITY,
            6 => state.elapsed += 1,
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&(effect.kind() as u8, state)).unwrap();
        assert_eq!(
            restore(&mut effect, &invalid),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&effect), original);
    }
    for mut other in [
        PitchShift::new(1, 48000, &acacia_audio_core::AudioMemory::default()).unwrap(),
        PitchShift::new(2, 44100, &acacia_audio_core::AudioMemory::default()).unwrap(),
    ] {
        let before = save(&other);
        assert_eq!(
            restore(&mut other, &original),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&other), before);
    }
}

fn restore(source: &mut PitchShift, bytes: &[u8]) -> Result<(), DspSnapshotError> {
    let mut result = Ok(());
    let operations = measure_memory_operations(|| {
        result = source.restore_snapshot(bytes);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    result
}
