use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn save(processor: &TimePitchProcessor) -> Vec<u8> {
    let expected = postcard::to_stdvec(&processor.snapshot_state()).unwrap();
    let mut bytes = vec![0; expected.len()];
    let operations = measure_memory_operations(|| {
        assert_eq!(
            postcard::to_slice(&processor.snapshot_state(), &mut bytes).unwrap(),
            expected
        );
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    bytes
}

fn input(index: usize, channels: usize) -> [f32; crate::effects::MAX_CHANNELS] {
    let mut frame = [0.0; crate::effects::MAX_CHANNELS];
    for (channel, sample) in frame.iter_mut().take(channels).enumerate() {
        *sample = ((index * 7 + channel * 3) as f32 * 0.017).sin();
    }
    frame
}

fn rates(index: usize) -> (f64, f64) {
    (
        [0.25, 4.0, 0.7, 1.3][index / 173 % 4],
        [4.0, 0.25, 1.37][index / 113 % 3],
    )
}

fn warm(processor: &mut TimePitchProcessor, frames: usize) {
    let mut output = [0.0; crate::effects::MAX_CHANNELS];
    for index in 0..frames {
        let (tempo, pitch) = rates(index);
        assert!(processor.push(&input(index, processor.channels)[..processor.channels], tempo, pitch));
        if index % 37 == 0 {
            while processor.pop(&mut output[..processor.channels]).is_some() {}
        }
    }
}

#[test]
fn time_pitch_snapshots_keep_partial_windows_queues_positions_and_changing_rates() {
    for window in [512, 2048, 4096] {
        for channels in [1, 2, 8] {
            for frames in [0, 317, window + 17, window * 2 + 13] {
                let mut original =
                    TimePitchProcessor::new(channels, 44100, window, &acacia_audio_core::AudioMemory::default())
                        .unwrap();
                warm(&mut original, frames);
                let bytes = save(&original);
                let mut restored =
                    TimePitchProcessor::new(channels, 44100, window, &acacia_audio_core::AudioMemory::default())
                        .unwrap();
                warm(&mut restored, frames + window + 379);
                restore(&mut restored, &bytes)
                    .unwrap_or_else(|error| panic!("window {window}, channels {channels}, frames {frames}: {error:?}"));
                assert_eq!(save(&restored), bytes);
                let mut expected = [0.0; crate::effects::MAX_CHANNELS];
                let mut actual = expected;
                let operations = measure_memory_operations(|| {
                    for index in frames..frames + window * 2 {
                        let (tempo, pitch) = rates(index);
                        let input = input(index, channels);
                        assert!(original.push(&input[..channels], tempo, pitch));
                        assert!(restored.push(&input[..channels], tempo, pitch));
                        loop {
                            let position = original.pop(&mut expected[..channels]);
                            assert_eq!(restored.pop(&mut actual[..channels]), position);
                            if position.is_none() {
                                break;
                            }
                            assert_eq!(actual, expected);
                        }
                    }
                });
                assert_eq!(operations.allocations, 0);
                assert_eq!(operations.deallocations, 0);
                assert_eq!(save(&restored), save(&original));
                original.reset();
                restored.reset();
                assert_eq!(save(&restored), save(&original));
            }
        }
    }
}

#[test]
fn time_pitch_restore_rejects_bad_shapes_cursors_and_a_later_channel_atomically() {
    let mut processor = TimePitchProcessor::new(2, 44100, 512, &acacia_audio_core::AudioMemory::default()).unwrap();
    warm(&mut processor, 5003);
    let original = save(&processor);
    for fault in 0..35 {
        let mut state: TimePitchState = postcard::from_bytes(&original).unwrap();
        assert!(!state.segments.is_empty());
        assert!(!state.positions.is_empty());
        match fault {
            0 => state.channels = 1,
            1 => state.sample_rate += 1,
            2 => state.window = 2048,
            3 => state.hop = 0,
            4 => {
                state.vocoders.pop();
            }
            5 => {
                state.windows.pop();
            }
            6 => {
                state.windows[1].pop();
            }
            7 => state.windows[1][0] = f32::NAN,
            8 => state.filled += 1,
            9 => state.input_frames = u64::MAX,
            10 => {
                state.stretched.pop();
            }
            11 => state.stretched[0] = f32::INFINITY,
            12 => state.synthesis_end = 1e9,
            13 => state.output_fraction = 1.0,
            14 => state.segments[0].frames = usize::MAX,
            15 => state.segments[0].pitch = 0.0,
            16 => state.segments[0].position = f64::NAN,
            17 => state.segments[0].source.frame = f64::INFINITY,
            18 => {
                state.output.pop_back();
            }
            19 => state.output[0] = f32::NAN,
            20 => {
                state.positions.pop_back();
            }
            21 => state.positions[0].step = 0.0,
            22 => state.positions[0].frame = state.input_frames as f64 + 1.0,
            23 => state
                .segments
                .resize(processor.segments.capacity() + 1, state.segments[0].clone()),
            24 => state.output.resize(processor.output.capacity() + 1, 0.0),
            25 => state
                .positions
                .resize(processor.positions.capacity() + 1, state.positions[0]),
            26 => {
                let mut json = serde_json::to_value(&state.vocoders[1]).unwrap();
                json["phase_accum"].as_array_mut().unwrap().pop();
                state.vocoders[1] = serde_json::from_value(json).unwrap();
            }
            27 => {
                for segment in &mut state.segments {
                    segment.frames = processor.hop * 4 + 1;
                }
                while state.segments.iter().map(|segment| segment.frames).sum::<usize>() <= MAX_FILTER_LOOKAHEAD * 4 + 2
                {
                    state.segments.push_back(state.segments[0].clone());
                }
                assert!(state.segments.len() <= processor.segments.capacity());
            }
            28 => state.format ^= 1,
            29..=34 => {
                let mut json = serde_json::to_value(&state.vocoders[1]).unwrap();
                match fault {
                    29 => json["length"] = 2048.into(),
                    30 => json["hop"] = 0.into(),
                    31 => json["fraction"] = 1.0.into(),
                    32 => json["advance"] = 1_000_000.into(),
                    33 => json["weight"][0] = (-1.0).into(),
                    34 => json["phase_accum"][0] = 10.0.into(),
                    _ => unreachable!(),
                }
                state.vocoders[1] = serde_json::from_value(json).unwrap();
            }
            _ => unreachable!(),
        }
        assert!(
            matches!(
                restore(&mut processor, &postcard::to_stdvec(&state).unwrap()),
                Err(AudioProcessorSnapshotError::InvalidState)
            ),
            "fault {fault}"
        );
        assert_eq!(save(&processor), original);
    }
}

#[test]
fn time_pitch_restored_full_output_keeps_backpressure_and_storage_capacity() {
    let mut original = TimePitchProcessor::new(2, 48000, 512, &acacia_audio_core::AudioMemory::default()).unwrap();
    while original.push(&[0.2, -0.1], 0.25, 4.0) {}
    let bytes = save(&original);
    let mut restored = TimePitchProcessor::new(2, 48000, 512, &acacia_audio_core::AudioMemory::default()).unwrap();
    restore(&mut restored, &bytes).unwrap();
    let mut expected = [0.0; 2];
    let mut actual = expected;
    let operations = measure_memory_operations(|| {
        assert!(!restored.push(&[0.2, -0.1], 0.25, 4.0));
        loop {
            let position = original.pop(&mut expected);
            assert_eq!(restored.pop(&mut actual), position);
            assert_eq!(actual, expected);
            if position.is_none() {
                break;
            }
        }
        assert!(original.push(&[0.3, 0.4], 4.0, 0.25));
        assert!(restored.push(&[0.3, 0.4], 4.0, 0.25));
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(save(&restored), save(&original));
}

fn restore(processor: &mut TimePitchProcessor, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
    let mut result = Ok(());
    let operations = measure_memory_operations(|| {
        result = (|| {
            let mut reader = crate::effects::snapshot::Reader::from_bytes(bytes);
            let saved = processor.read_snapshot(&mut reader)?;
            reader.finish()?;
            processor.restore_snapshot(saved);
            Ok(())
        })();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    result
}

#[test]
fn time_pitch_restore_requires_a_full_filter_lookahead_of_history_for_every_channel() {
    for channels in [2, 8] {
        let mut processor =
            TimePitchProcessor::new(channels, 44100, 512, &acacia_audio_core::AudioMemory::default()).unwrap();
        let original = save(&processor);
        let state: TimePitchState = postcard::from_bytes(&original).unwrap();
        assert_eq!(state.stretched.len(), MAX_FILTER_LOOKAHEAD * channels);
        for frames in [MAX_FILTER_LOOKAHEAD / channels, MAX_FILTER_LOOKAHEAD - 1] {
            let mut short: TimePitchState = postcard::from_bytes(&original).unwrap();
            short.stretched.truncate(frames * channels);
            assert!(
                matches!(
                    restore(&mut processor, &postcard::to_stdvec(&short).unwrap()),
                    Err(AudioProcessorSnapshotError::InvalidState)
                ),
                "channels {channels}, frames {frames}"
            );
            assert_eq!(save(&processor), original);
        }
        restore(&mut processor, &original).unwrap();
        assert_eq!(save(&processor), original);
    }
}
