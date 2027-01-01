use crate::*;
use acacia_audio_core::engine::AudioClipInternal;

use acacia_audio_core::{AudioError, AudioMemoryCategory, clip::AudioClip};
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn state() -> AudioState {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    AudioState::new(sender, &AudioMixerSettings::default())
}

#[test]
fn rust_spatializer_registry_copies_names_and_boxes_only_after_admission() {
    let mut audio = state();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let factory = move |_| {
        observed.fetch_add(1, Ordering::Relaxed);
        Err(AudioError::InvalidClipMetadata)
    };
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let used = memory.usage(category).reserved_bytes;
        memory.set_limit(category, used).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                audio.register_spatializer("rust", factory.clone()),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert!(
            audio
                .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("rust")))
                .is_err()
        );
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let operations = measure_memory_operations(|| audio.register_spatializer("rust", factory).unwrap());
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(retained - baseline, operations.allocated_bytes);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    audio
        .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("rust")))
        .unwrap();
    assert_eq!(memory.usage(None).reserved_bytes - retained, 4);
    audio.set_default_spatializer(None).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(audio);
    assert_eq!(Arc::strong_count(&calls), 1);
}

#[test]
fn spatializer_replacement_and_default_selection_keep_previous_state_on_budget_failure() {
    let mut audio = state();
    let memory = audio.memory();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    audio
        .register_spatializer("rust", move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
            Err(AudioError::InvalidClipMetadata)
        })
        .unwrap();
    audio
        .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("rust")))
        .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let panning = acacia_audio_spatial::AudioSpatializer::PANNING;
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            audio.register_spatializer("rust", |_| unreachable!()),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert!(matches!(
            audio.set_default_spatializer(Some(&panning)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let clip = AudioClip::buffered(Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0);
    assert!(matches!(
        audio.play(&clip, &AudioPlayOptions::default()),
        Err(AudioError::InvalidClipMetadata)
    ));
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "old default and factory survive both rejected edits"
    );
    let operations = measure_memory_operations(|| audio.set_default_spatializer(None).unwrap());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocated_bytes, 4);
}
