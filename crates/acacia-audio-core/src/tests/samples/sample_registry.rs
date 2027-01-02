use super::*;
use crate::engine::AudioClipInternal;
use crate::memory::AudioMemoryInternal;
use crate::memory::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn pcm() -> AudioClip {
    AudioClip::buffered(vec![0.25; 16].into(), 48_000, 1, 16, 16.0 / 48_000.0)
}

#[test]
fn sample_registry_accounts_for_tables_while_deduplicating_shared_payloads() {
    let memory = AudioMemory::default();
    let clip = pcm();
    let cloned = clip.clone();
    let encoded = crate::engine::streaming_encoded_clip(
        Default::default(),
        crate::AudioCodec::Wav,
        Arc::from([0u8; 8]),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let operations = measure_memory_operations(|| memory.admit([&clip, &cloned, &encoded]).unwrap());
    let table = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    let AudioClipData::Streaming { path: encoded_path, .. } = &encoded.data else {
        unreachable!()
    };
    let path_bytes = path::storage_bytes(encoded_path).unwrap();
    let pcm_metadata = clip.metadata.storage_bytes().unwrap() + 2 * size_of::<Record>() as u64;
    assert!(table > 0);
    assert_eq!(
        table,
        operations.allocated_bytes - operations.deallocated_bytes
            + clip.metadata.storage_bytes().unwrap()
            + encoded.metadata.storage_bytes().unwrap()
            + path_bytes
    );
    assert_eq!(memory.samples().pcm_bytes, 64);
    assert_eq!(memory.samples().encoded_bytes, 8);
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(retained, 72 + table);
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| memory.admit([&encoded, &cloned, &clip]).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(clip);
    assert_eq!(memory.samples().pcm_bytes, 64);
    drop(cloned);
    assert_eq!(memory.samples().pcm_bytes, 0);
    assert_eq!(memory.samples().encoded_bytes, 8);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        table - pcm_metadata
    );
    drop(encoded);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn sample_registry_refuses_table_storage_and_releases_partial_batch_preparation() {
    let clip = pcm();
    let second = pcm();
    let measured = AudioMemory::default();
    measured.admit([&clip]).unwrap();
    let table = measured.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    drop(measured);
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.admit([&clip]),
            Err(AudioError::MemoryBudget {
                category: Some(AudioMemoryCategory::Dsp),
                ..
            })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    memory.set_limit(Some(AudioMemoryCategory::Dsp), table).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.admit([&clip, &second]),
            Err(AudioError::MemoryBudget {
                category: Some(AudioMemoryCategory::Dsp),
                ..
            })
        ));
    });
    assert!(operations.allocations > 0);
    assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.samples().resident_bytes(), 0);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    memory.admit([&clip]).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 64);
    assert_eq!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes, table);
    drop(clip);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn sample_registry_growth_failure_keeps_existing_residency_and_sample_quota() {
    let memory = AudioMemory::default();
    let first = pcm();
    let second = pcm();
    let third = pcm();
    memory.admit([&first, &second]).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let samples = memory.usage(Some(AudioMemoryCategory::Samples)).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(memory.admit([&third]), Err(AudioError::MemoryBudget { .. })));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(memory.samples().pcm_bytes, 128);
    memory.set_limit(None, u64::MAX).unwrap();
    memory.set_limit(Some(AudioMemoryCategory::Samples), samples).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.admit([&first, &third]),
            Err(AudioError::MemoryBudget {
                category: Some(AudioMemoryCategory::Samples),
                ..
            })
        ));
    });
    assert!(operations.allocations > 0);
    assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(Some(AudioMemoryCategory::Samples), u64::MAX).unwrap();
    let operations = measure_memory_operations(|| memory.admit([&third]).unwrap());
    assert_eq!(
        memory.usage(None).reserved_bytes - retained - 64 - third.metadata.storage_bytes().unwrap(),
        operations.allocated_bytes - operations.deallocated_bytes
    );
    assert_eq!(memory.samples().pcm_bytes, 192);
    drop((first, second, third));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_sample_admission_releases_decode_headroom_when_registry_storage_is_refused() {
    let memory = AudioMemory::default();
    let clip = pcm();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        memory.allocate_clip(64, None, || Ok(clip)),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Dsp),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.samples().resident_bytes(), 0);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let clip = pcm();
    let prepared = memory.allocate_clip(64, None, || Ok(clip)).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 64);
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn sample_export_admits_a_clip_its_reservation_covers_and_refuses_a_larger_one() {
    let memory = AudioMemory::default();
    let layout = crate::AudioSpeakerLayout::stereo();
    let pcm_bytes = 16 * size_of::<f32>() as u64;
    let exported = |export: &crate::memory::SampleExport| AudioClip {
        metadata: export.metadata(),
        ..AudioClip::buffered(vec![0.5; 16].into(), 48_000, 2, 8, 8.0 / 48_000.0)
    };

    let export = memory.reserve_sample_export(&layout).unwrap();
    let clip = exported(&export);
    let mut reservation = memory.reserve(AudioMemoryCategory::Samples, pcm_bytes - 1).unwrap();
    assert!(matches!(
        export.admit(&clip, &mut reservation),
        Err(AudioError::InvalidParameter { .. })
    ));
    assert_eq!(memory.samples().pcm_bytes, 0);
    drop((clip, reservation));
    assert_eq!(memory.usage(None).reserved_bytes, 0);

    let export = memory.reserve_sample_export(&layout).unwrap();
    let clip = exported(&export);
    let mut reservation = memory.reserve(AudioMemoryCategory::Samples, pcm_bytes).unwrap();
    export.admit(&clip, &mut reservation).unwrap();
    drop(reservation);
    assert_eq!(memory.samples().pcm_bytes, pcm_bytes);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Samples)).reserved_bytes,
        pcm_bytes
    );
    assert_eq!(clip.metadata.speaker_layout, Some(layout));
    drop(clip);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
