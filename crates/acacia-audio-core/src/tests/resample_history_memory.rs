use super::*;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn wide_resample_history_refuses_before_allocation_and_follows_the_voice_history() {
    let memory = AudioMemory::default();
    for channels in [9, 12, 64] {
        let bytes = PreparedResampleHistory::storage_bytes(channels) as u64;
        memory.set_limit(None, bytes - 1).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                PreparedResampleHistory::new(channels, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(None, bytes).unwrap();
        let prepared = PreparedResampleHistory::new(channels, &memory).unwrap();
        assert_eq!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes, bytes);
        let mut history = ResampleHistory::new(prepared);
        let input = vec![0.25; usize::from(channels) * 13];
        let operations = measure_memory_operations(|| {
            history.advance(&input, 13, usize::from(channels));
            assert_eq!(history.samples(), input);
            history.clear();
            assert!(history.samples().is_empty());
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, bytes);
        drop(history);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn inline_resample_history_needs_no_heap_budget_and_invalid_width_is_not_admitted() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        for channels in [1, 2, 8] {
            let history = PreparedResampleHistory::new(channels, &memory).unwrap();
            assert!(history.supports(usize::from(channels)));
        }
        for channels in [0, 65] {
            assert!(matches!(
                PreparedResampleHistory::new(channels, &memory),
                Err(AudioError::InvalidParameter { .. })
            ));
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).rejected_allocations, 0);
}

#[test]
fn input_resample_history_keeps_its_split_stream_reservation_after_outer_storage_drops() {
    let memory = AudioMemory::default();
    let bytes = PreparedResampleHistory::storage_bytes(12) as u64;
    let mut outer = memory.reserve(AudioMemoryCategory::Streams, bytes + 16).unwrap();
    let prepared = PreparedResampleHistory::from_admitted(12, Some(outer.split(bytes))).unwrap();
    drop(outer);
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Streams)).reserved_bytes, bytes);
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes, 0);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn recorded_history_holds_whole_frames_of_up_to_one_filter_span() {
    let span = crate::resample::MAX_FILTER_LOOKAHEAD;
    for channels in [1_u16, 2, 8, 64] {
        let width = usize::from(channels);
        assert!(ResampleHistory::validate_recorded(&[], channels).is_ok());
        assert!(ResampleHistory::validate_recorded(&vec![0; span * width], channels).is_ok());
        assert!(ResampleHistory::validate_recorded(&vec![0; (span + 1) * width], channels).is_err());
        if width > 1 {
            assert!(ResampleHistory::validate_recorded(&vec![0; width + 1], channels).is_err());
        }
    }
    for channels in [0, 65] {
        assert!(matches!(
            ResampleHistory::validate_recorded(&[], channels),
            Err(AudioError::InvalidParameter { .. })
        ));
    }
}

#[test]
fn restoring_recorded_history_replays_its_samples_within_the_prepared_width() {
    let samples = [0.25_f32, -0.5, 1.0, 2.0];
    let bits: Vec<_> = samples.iter().map(|sample| sample.to_bits()).collect();
    let mut history = ResampleHistory::default();
    history.restore_recorded(&bits, 2).unwrap();
    assert_eq!(history.samples(), samples);
    let wide = vec![0.5_f32.to_bits(); 12];
    assert!(matches!(
        history.restore_recorded(&wide, 12),
        Err(AudioError::InvalidParameter { .. })
    ));
    assert!(history.restore_recorded(&bits[..3], 2).is_err());
    assert_eq!(history.samples(), samples);
    let mut prepared = ResampleHistory::new(PreparedResampleHistory::new(12, &AudioMemory::default()).unwrap());
    prepared.restore_recorded(&wide, 12).unwrap();
    assert_eq!(prepared.samples(), vec![0.5; 12]);
}
