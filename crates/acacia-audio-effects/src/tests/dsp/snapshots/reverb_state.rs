use super::*;

fn save(effect: &Reverb) -> Vec<u8> {
    let mut bytes = vec![0; effect.snapshot_size().unwrap()];
    effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap();
    bytes
}

#[test]
fn reverb_snapshot_rejects_invalid_history_without_partially_restoring() {
    let mut effect = Reverb::new(2, 1000, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.process(&mut [0.5; 262], 131, 2, 1000, None);
    let before = save(&effect);
    for fault in 0..19 {
        let (kind, mut state): (u8, ReverbState<Vec<f32>>) = postcard::from_bytes(&before).unwrap();
        match fault {
            0 => state.values[0] = f32::NAN,
            1 => state.channels = 1,
            2 => {
                state.channel_gains.pop();
            }
            3 => state.channel_gains[0] = 1.1,
            4 => state.line_capacity = 0,
            5 => {
                state.lines.pop();
            }
            6 => state.line_lengths[0] = 0,
            7 => state.line_lengths[0] = state.line_capacity,
            8 => state.line_write = state.line_capacity,
            9 => {
                state.damping_state.pop();
            }
            10 => state.damping_coefficient = f32::NAN,
            11 => state.feedback_gains[0] = 1.1,
            12 => state.pre_delay_capacity = 0,
            13 => {
                state.pre_delay.pop();
            }
            14 => state.pre_delay_frames = state.pre_delay_capacity,
            15 => state.pre_delay_position = state.pre_delay_capacity,
            16 => state.lines[0] = f32::INFINITY,
            17 => state.damping_state[0] = f32::NAN,
            18 => state.pre_delay[0] = f32::INFINITY,
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&(kind, state)).unwrap();
        assert_eq!(
            effect.restore_snapshot(&invalid),
            Err(AudioProcessorSnapshotError::InvalidState),
            "fault {fault}"
        );
        assert_eq!(save(&effect), before, "fault {fault}");
    }
    for mut other in [
        Reverb::new(1, 1000, &acacia_audio_core::AudioMemory::default()).unwrap(),
        Reverb::new(2, 2000, &acacia_audio_core::AudioMemory::default()).unwrap(),
    ] {
        let unchanged = save(&other);
        assert_eq!(
            other.restore_snapshot(&before),
            Err(AudioProcessorSnapshotError::InvalidState)
        );
        assert_eq!(save(&other), unchanged);
    }
}
