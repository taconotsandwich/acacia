use crate::mixer::sidechain::SidechainHistory;
use acacia_audio_capture_api::RecordedSidechainHistory;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_effects::DspSidechainInternal;
use acacia_audio_effects::dsp::DspSidechain;

#[test]
fn detector_history_keeps_channel_polarity_and_a_fixed_clock_delay() {
    let mut history = SidechainHistory::default();
    history.prepare(4, 2, &AudioMemory::default()).unwrap();
    history.record(&[1.0, -1.0, 2.0, -2.0], 2, 100);
    history.record(&[3.0, -3.0, 4.0, -4.0], 2, 102);
    assert_eq!(history.input(104).delay_frames(), 4);
    assert_eq!(history.input(104).channels(), 2);
    assert_eq!(history.input(104).frame(0), Some([1.0, -1.0].as_slice()));
    assert_eq!(
        history.input(104).at(3).frame(0),
        Some([4.0, -4.0].as_slice())
    );
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        history.record(&[5.0, -5.0, 6.0, -6.0, 7.0, -7.0, 8.0, -8.0], 2, 104);
        assert_eq!(history.input(104).frame(0), Some([1.0, -1.0].as_slice()));
        assert_eq!(history.input(108).frame(3), Some([8.0, -8.0].as_slice()));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    history.record(&[9.0, -9.0], 2, 200);
    assert!(history.input(200).frame(0).is_none());
    assert_eq!(history.input(204).frame(0), Some([9.0, -9.0].as_slice()));
    history.record(&[10.0], 1, 201);
    assert!(history.input(204).frame(0).is_none());
}

#[test]
fn detector_history_preparation_refusal_preserves_the_existing_input() {
    let memory = AudioMemory::default();
    let mut history = SidechainHistory::default();
    history.prepare(4, 2, &memory).unwrap();
    history.record(&[0.5, -0.5], 2, 0);
    let reserved = memory.usage(None).reserved_bytes;
    memory.set_limit(None, reserved).unwrap();
    assert!(matches!(
        history.prepare(8, 2, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    assert_eq!(history.input(4).frame(0), Some([0.5, -0.5].as_slice()));
    drop(history);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn detector_history_replay_validates_pcm_shape_and_preserves_the_clock() {
    let recorded = RecordedSidechainHistory {
        levels: vec![0.5; 8],
        pcm: [0.5, -0.5].repeat(8),
        channels: 2,
        delay_frames: 4,
        range: 16..24,
    };
    recorded.validate(4, 2).unwrap();
    let mut malformed = recorded.clone();
    malformed.pcm[3] = f32::NAN;
    assert!(malformed.validate(4, 2).is_err());
    malformed.pcm[3] = -0.5;
    malformed.pcm.pop();
    assert!(malformed.validate(4, 2).is_err());
    assert!(recorded.validate(4, 1).is_err());
    let history = SidechainHistory::from_recorded(recorded, &AudioMemory::default()).unwrap();
    assert_eq!(history.input(20).frame(0), Some([0.5, -0.5].as_slice()));
    assert!(history.input(16).frame(0).is_none());
}

#[test]
fn borrowed_detector_input_rejects_invalid_frames_and_bounds_reads() {
    assert!(DspSidechain::new(&[1.0], 0).is_err());
    assert!(DspSidechain::new(&[1.0], 2).is_err());
    assert!(DspSidechain::new(&[], acacia_audio_core::MAX_AUDIO_CHANNELS + 1).is_err());
    let samples = [0.5, -0.5, 0.25, -0.25];
    let input = DspSidechain::new(&samples, 2).unwrap();
    assert_eq!(input.frame(1), Some([0.25, -0.25].as_slice()));
    assert!(input.frame(2).is_none());
    assert!(input.at(usize::MAX).frame(1).is_none());
    assert!(DspSidechain::new(&[], 2).unwrap().frame(0).is_none());
}

#[test]
fn invalid_history_formats_preserve_prepared_input_and_admission() {
    let memory = AudioMemory::default();
    let mut history = SidechainHistory::default();
    history.prepare(4, 2, &memory).unwrap();
    history.record(&[0.5, -0.5], 2, 0);
    let reserved = memory.usage(None).reserved_bytes;
    for (frames, channels) in [
        (0, 2),
        (4, 0),
        (4, acacia_audio_core::MAX_AUDIO_CHANNELS + 1),
    ] {
        assert!(history.prepare(frames, channels, &memory).is_err());
        assert_eq!(memory.usage(None).reserved_bytes, reserved);
        assert_eq!(history.input(4).frame(0), Some([0.5, -0.5].as_slice()));
    }
    let empty = RecordedSidechainHistory {
        levels: Vec::new(),
        pcm: Vec::new(),
        channels: 2,
        delay_frames: 0,
        range: 0..0,
    };
    assert!(empty.validate(0, 2).is_err());
}

#[test]
fn detector_pcm_is_identical_before_or_after_the_key_records_variable_blocks() {
    let mut history = SidechainHistory::default();
    history.prepare(8, 2, &AudioMemory::default()).unwrap();
    let source: Vec<f32> = (0..256)
        .flat_map(|frame| {
            let sample = frame as f32 / 256.0;
            [sample, -sample]
        })
        .collect();
    let mut start = 0usize;
    for count in [1, 7, 2, 4, 8].into_iter().cycle().take(40) {
        let expected: Vec<_> = (0..count)
            .map(|index| {
                history
                    .input(start as u64)
                    .frame(index)
                    .map(<[f32]>::to_vec)
            })
            .collect();
        history.record(&source[start * 2..(start + count) * 2], 2, start as u64);
        for (index, previous) in expected.iter().enumerate() {
            assert_eq!(
                history.input(start as u64).frame(index),
                previous.as_deref()
            );
            if let Some(frame) = (start + index).checked_sub(8) {
                assert_eq!(previous.as_deref(), Some(&source[frame * 2..frame * 2 + 2]));
            } else {
                assert!(previous.is_none());
            }
        }
        start += count;
    }
}
