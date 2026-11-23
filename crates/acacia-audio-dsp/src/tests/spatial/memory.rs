use super::renderer_memory::admitted;
use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

fn measurements() -> [HrtfMeasurement; 1] {
    [HrtfMeasurement {
        azimuth: 0.4,
        elevation: 0.2,
        left: vec![0.5, 0.2, -0.1, 0.0],
        right: vec![0.0, 0.5, 0.2, -0.1],
    }]
}

#[test]
fn hrtf_dataset_admission_matches_retained_allocations_and_follows_final_owner() {
    let memory = AudioMemory::default();
    let measurements = measurements();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            HrtfDataset::new(48000, &measurements, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let dataset = admitted(&memory, || {
        HrtfDataset::new(48000, &measurements, &memory).unwrap()
    });
    let bytes = memory.usage(None).reserved_bytes;
    let retained = Arc::clone(&dataset);
    drop(dataset);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(HrtfDataset::new(48000, &measurements, &memory).is_err());
    memory.set_limit(None, bytes).unwrap();
    drop(admitted(&memory, || {
        HrtfDataset::new(48000, &measurements, &memory).unwrap()
    }));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn kemar_cache_shares_only_within_its_budget_and_releases_unused_datasets() {
    let memory = AudioMemory::default();
    let other = AudioMemory::default();
    let dataset = admitted(&memory, || HrtfDataset::kemar(44100, &memory).unwrap());
    let bytes = memory.usage(None).reserved_bytes;
    memory.set_limit(None, bytes).unwrap();
    let mut shared = None;
    let operations = measure_memory_operations(|| {
        shared = Some(HrtfDataset::kemar(44100, &memory).unwrap());
    });
    let shared = shared.unwrap();
    assert!(Arc::ptr_eq(&dataset, &shared));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    other.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            HrtfDataset::kemar(44100, &other),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    other
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let independent = admitted(&other, || HrtfDataset::kemar(44100, &other).unwrap());
    assert!(!Arc::ptr_eq(&dataset, &independent));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(dataset);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(other.usage(None).reserved_bytes, bytes);
    drop(independent);
    assert_eq!(other.usage(None).reserved_bytes, 0);
}

#[test]
fn measured_renderer_admission_covers_box_and_histories_without_callback_allocation() {
    let memory = AudioMemory::default();
    let dataset = HrtfDataset::new(48000, &measurements(), &memory).unwrap();
    let base = memory.usage(None).reserved_bytes;
    memory.set_limit(None, base).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            MeasuredHrtf::new(Arc::clone(&dataset)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut renderer = admitted(&memory, || MeasuredHrtf::new(Arc::clone(&dataset)).unwrap());
    let operations = measure_memory_operations(|| {
        renderer.set_direction(0.4, 0.2);
        for _ in 0..97 {
            renderer.process([0.3, -0.1]);
        }
        renderer.reset();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(renderer);
    assert_eq!(memory.usage(None).reserved_bytes, base);
    drop(dataset);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn hrtf_resampling_budgets_temporary_overlap_and_preserves_source_on_refusal() {
    // Other tests may retain the process-wide table after this conversion. Keep
    // its allocation outside the per-owner measurement on every test schedule.
    let _coefficients = AudioMemory::default().resample_bank().unwrap();
    let memory = AudioMemory::default();
    let source = HrtfDataset::new(48000, &measurements(), &memory).unwrap();
    let base = memory.usage(None).reserved_bytes;
    let target = admitted(&memory, || source.resampled(96000, &memory).unwrap());
    let retained = memory.usage(None).reserved_bytes;
    let peak = memory.usage(None).peak_bytes;
    assert!(peak > retained);
    assert_eq!(target.frames, 2 * source.frames);
    drop(target);
    memory.set_limit(None, peak - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            source.resampled(96000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, base);
    assert_eq!(source.responses[0].samples[0], [0.5, 0.0]);
    memory.set_limit(None, peak).unwrap();
    drop(admitted(&memory, || {
        source.resampled(96000, &memory).unwrap()
    }));
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
