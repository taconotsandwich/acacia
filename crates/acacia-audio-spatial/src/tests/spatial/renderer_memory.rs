use super::*;
use crate::PreparedSpatializers;
use crate::spatial::renderers::PreparedSpatializersInternal;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

pub(super) fn admitted<T>(memory: &AudioMemory, build: impl FnOnce() -> T) -> T {
    let before = memory.usage(None).reserved_bytes;
    let mut value = None;
    let operations = measure_memory_operations(|| {
        value = Some(build());
        // Include control-side cache collection in the measured lifetime, just
        // as the resident budget query below does before reporting its total.
        memory.usage(None);
    });
    let value = value.unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes - before,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    value
}

#[test]
fn panning_renderer_box_is_admitted_before_allocation_and_released_on_drop() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            build(BuiltInSpatializer::Panning, 48000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    drop(admitted(&memory, || {
        build(BuiltInSpatializer::Panning, 48000, &memory).unwrap()
    }));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_spatializers_admit_before_factory_and_transfer_renderer_ownership() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let mut calls = 0;
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedSpatializers::new(
                || {
                    calls += 1;
                    build(BuiltInSpatializer::Panning, 48000, &memory)
                },
                &memory
            ),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(calls, 0);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = admitted(&memory, || {
        PreparedSpatializers::new(|| build(BuiltInSpatializer::Panning, 48000, &memory), &memory).unwrap()
    });
    let before = memory.usage(None).reserved_bytes;
    let mut renderers = None;
    let operations = measure_memory_operations(|| renderers = Some(prepared.into_renderers()));
    assert_eq!(operations.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, before - operations.deallocated_bytes);
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(renderers);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn failed_spatializer_factory_releases_prepared_listener_boxes_and_admission() {
    let memory = AudioMemory::default();
    let mut calls = 0;
    let result = PreparedSpatializers::new(
        || {
            calls += 1;
            if calls == 4 {
                return Err(AudioError::InvalidParameter {
                    name: "test factory",
                    reason: "injected refusal",
                });
            }
            build(BuiltInSpatializer::Panning, 48000, &memory)
        },
        &memory,
    );
    assert!(result.is_err());
    assert_eq!(calls, 4);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_spatializers_record_their_builtin_kind_with_its_rate() {
    let memory = AudioMemory::default();
    let mut prepared =
        PreparedSpatializers::new(|| build(BuiltInSpatializer::Panning, 48000, &memory), &memory).unwrap();
    assert_eq!((prepared.builtin(), prepared.sample_rate()), (None, None));
    prepared.set_builtin(Some(BuiltInSpatializer::Panning), 48000);
    assert_eq!(
        (prepared.builtin(), prepared.sample_rate()),
        (Some(BuiltInSpatializer::Panning), Some(48000))
    );
    prepared.set_builtin(None, 44100);
    assert_eq!((prepared.builtin(), prepared.sample_rate()), (None, None));
}
