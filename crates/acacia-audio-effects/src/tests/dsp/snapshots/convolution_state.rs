use super::*;

fn save(effect: &ConvolutionReverb) -> Vec<u8> {
    let mut bytes = vec![0; effect.snapshot_size().unwrap()];
    effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap();
    bytes
}

#[test]
fn convolution_snapshot_rejects_invalid_partitions_and_cursors_before_restoration() {
    let mut effect =
        ConvolutionReverb::new(7, 2, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_impulse_response(&[0.25; 38], 2).unwrap();
    effect.process(&mut [0.5; 42], 21, 2, 48000, None);
    let before = save(&effect);
    for fault in 0..19 {
        let (kind, mut state): (u8, ConvolutionState<Vec<f32>, Vec<[f32; 2]>>) =
            postcard::from_bytes(&before).unwrap();
        match fault {
            0 => state.values[0] = f32::NAN,
            1 => state.gain = f32::NAN,
            2 => state.channels = 1,
            3 => state.partition_size = 0,
            4 => state.fft_size += 1,
            5 => {
                state.time_windows.pop();
            }
            6 => state.ir_channels = 1,
            7 => state.ir_frames += 1,
            8 => state.partition_count += 1,
            9 => {
                state.ir_partitions.pop();
            }
            10 => {
                state.input_fdl.pop();
            }
            11 => state.head = state.partition_count,
            12 => state.block_fill = state.partition_size,
            13 => state.time_windows[0] = f32::INFINITY,
            14 => state.ir_partitions[1][0] = f32::NAN,
            15 => state.input_fdl[1][0] = f32::INFINITY,
            16 => state.ir_partitions[0][1] = 0.25,
            17 => state.input_fdl[state.partition_size][1] = 0.25,
            18 => state.gain = -1.0,
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&(kind, state)).unwrap();
        assert_eq!(
            effect.restore_snapshot(&invalid),
            Err(DspSnapshotError::InvalidState),
            "fault {fault}"
        );
        assert_eq!(save(&effect), before, "fault {fault}");
    }
    for (frames, channels, impulse_frames) in [(8, 1, 19), (16, 2, 19), (8, 2, 17)] {
        let mut other =
            ConvolutionReverb::new(frames, channels, &acacia_audio_core::AudioMemory::default())
                .unwrap();
        other
            .set_impulse_response(&vec![0.25; impulse_frames * channels], channels)
            .unwrap();
        let unchanged = save(&other);
        assert_eq!(
            other.restore_snapshot(&before),
            Err(DspSnapshotError::InvalidState)
        );
        assert_eq!(save(&other), unchanged);
    }
}
