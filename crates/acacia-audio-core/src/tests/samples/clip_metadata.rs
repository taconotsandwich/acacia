use super::*;
use crate::memory::AudioMemoryInternal;
use crate::memory::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn metadata() -> crate::AudioClipMetadata {
    let mut cues = Vec::with_capacity(8);
    let mut label = String::with_capacity(65_536);
    label.push_str("start");
    let mut note = String::with_capacity(32);
    note.push_str("first phrase");
    cues.push(crate::AudioCue {
        id: 1,
        frame: 0,
        label,
        note,
    });
    let mut loops = Vec::with_capacity(4);
    loops.push(crate::AudioSampleLoop {
        start: 0,
        end: 16,
        ..Default::default()
    });
    let mut speakers = Vec::with_capacity(8);
    speakers.extend([crate::Speaker::FrontLeft, crate::Speaker::FrontRight]);
    crate::AudioClipMetadata {
        cues,
        loops,
        speaker_layout: Some(crate::SpeakerLayout::new(speakers).unwrap()),
        ..Default::default()
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(vec![0.25; 32].into(), 48_000, 2, 16, 16.0 / 48_000.0)
}

#[test]
fn clip_metadata_accounts_for_capacity_and_survives_the_last_clip() {
    let memory = AudioMemory::default();
    let mut source = clip();
    let mut owned = None;
    let created = measure_memory_operations(|| owned = Some(Arc::new(metadata())));
    source.metadata = owned.unwrap();
    let metadata_bytes = source.metadata.storage_bytes().unwrap();
    assert_eq!(
        metadata_bytes,
        created.allocated_bytes - created.deallocated_bytes
    );
    let external = source.metadata.clone();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let admitted = measure_memory_operations(|| memory.admit([&source]).unwrap());
    let tables = admitted.allocated_bytes - admitted.deallocated_bytes;
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
        metadata_bytes + tables
    );
    assert_eq!(memory.samples().pcm_bytes, 128);
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let repeated = measure_memory_operations(|| memory.admit([&source]).unwrap());
    assert_eq!(repeated, MemoryOperations::default());
    drop(source);
    assert_eq!(memory.samples().resident_bytes(), 0);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        metadata_bytes + size_of::<Record>() as u64
    );
    drop(external);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn clip_metadata_quota_failure_preserves_existing_shared_sample_admission() {
    let memory = AudioMemory::default();
    let first = clip();
    memory.admit([&first]).unwrap();
    let mut replacement = first.clone();
    replacement.metadata = Arc::new(metadata());
    let before = memory.usage(None).reserved_bytes;
    let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), dsp + 1024)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.admit([&first, &replacement]),
            Err(AudioError::MemoryBudget {
                category: Some(AudioMemoryCategory::Dsp),
                ..
            })
        ));
    });
    assert!(operations.allocations > 0);
    assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert_eq!(memory.samples().pcm_bytes, 128);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    memory.admit([&replacement]).unwrap();
    assert_eq!(memory.samples().pcm_bytes, 128);
    assert!(memory.usage(None).reserved_bytes > before + 65_536);
    drop((first, replacement));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn clip_metadata_copy_on_write_retains_each_live_version_without_duplicate_samples() {
    let memory = AudioMemory::default();
    let mut first = clip();
    first.metadata = Arc::new(metadata());
    memory.admit([&first]).unwrap();
    let old = first.metadata.clone();
    let changed = first
        .clone()
        .with_speaker_layout(crate::SpeakerLayout::discrete(2).unwrap())
        .unwrap();
    assert!(!Arc::ptr_eq(&first.metadata, &changed.metadata));
    let new = changed.metadata.clone();
    memory.admit([&changed]).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(memory.samples().pcm_bytes, 128);
    drop(first);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    let old_bytes = old.storage_bytes().unwrap() + size_of::<Record>() as u64;
    drop(old);
    assert_eq!(memory.usage(None).reserved_bytes, retained - old_bytes);
    drop(changed);
    assert_eq!(memory.samples().pcm_bytes, 0);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        retained - old_bytes - 128 - size_of::<Record>() as u64
    );
    drop(new);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn file_backed_clips_admit_metadata_without_counting_it_as_sample_bytes() {
    let memory = AudioMemory::default();
    let source = AudioClip::streaming(
        "unused.wav".into(),
        crate::AudioCodec::Wav,
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    );
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.admit([&source]),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.samples().resident_bytes(), 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    memory.admit([&source]).unwrap();
    assert_eq!(memory.samples().resident_bytes(), 0);
    assert!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes
            > source.metadata.storage_bytes().unwrap()
    );
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_metadata_refusal_releases_pcm_and_decode_headroom() {
    let memory = AudioMemory::default();
    let mut source = clip();
    source.metadata = Arc::new(metadata());
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), 1024)
        .unwrap();
    assert!(matches!(
        memory.allocate_clip(128, None, || Ok(source)),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Dsp),
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.samples().resident_bytes(), 0);
}

#[test]
fn recording_metadata_prepayment_matches_its_allocations_and_copied_layout() {
    let mut speakers = Vec::with_capacity(12);
    speakers.extend([crate::Speaker::FrontLeft, crate::Speaker::FrontRight]);
    for layout in [
        crate::SpeakerLayout::new(speakers).unwrap(),
        crate::SpeakerLayout::discrete(2).unwrap(),
    ] {
        let memory = AudioMemory::default();
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        let mut prepared = None;
        let operations = measure_memory_operations(|| {
            prepared = Some(memory.reserve_sample_export(&layout).unwrap());
        });
        assert_eq!(
            memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes,
            operations.allocated_bytes - operations.deallocated_bytes
        );
        assert_eq!(memory.samples().resident_bytes(), 0);
        let prepared = prepared.unwrap();
        assert_eq!(prepared.metadata().speaker_layout.as_ref(), Some(&layout));
        drop(prepared);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn metadata_preparation_rejects_before_its_builder_and_does_not_hold_the_owner_lock() {
    let memory = AudioMemory::default();
    let bytes = crate::memory::arc_storage_bytes::<crate::AudioClipMetadata>() as u64;
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let mut called = false;
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.allocate_metadata(bytes, || {
                called = true;
                Ok(Default::default())
            }),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert!(!called);
    assert_eq!(operations, MemoryOperations::default());
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let prepared = memory
        .allocate_metadata(bytes, || {
            assert!(memory.usage(None).reserved_bytes > bytes);
            Ok(Default::default())
        })
        .unwrap();
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn metadata_preparation_accounts_for_its_entire_build_and_reuses_admission_at_the_limit() {
    let memory = AudioMemory::default();
    let bytes = metadata().storage_bytes().unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut result = None;
    let operations = measure_memory_operations(|| {
        result = Some(memory.allocate_metadata(bytes, || Ok(metadata())).unwrap());
    });
    let retained = memory.usage(None).reserved_bytes;
    assert_eq!(
        retained,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let mut source = AudioClip::streaming(
        "unused.wav".into(),
        crate::AudioCodec::Wav,
        48_000,
        2,
        16,
        16.0 / 48_000.0,
    );
    source.metadata = result.unwrap();
    let AudioClipData::Streaming { path, .. } = &source.data else {
        unreachable!()
    };
    let prepared = memory.prepare_path(path).unwrap().unwrap();
    memory.finish_path(prepared);
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| memory.admit([&source]).unwrap());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn metadata_preparation_builder_failure_releases_temporary_storage_and_reservation() {
    let memory = AudioMemory::default();
    let bytes = metadata().storage_bytes().unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            memory.allocate_metadata(bytes, || {
                let _temporary = metadata();
                Err(AudioError::InvalidClipMetadata)
            }),
            Err(AudioError::InvalidClipMetadata)
        ));
    });
    assert!(operations.allocations > 0);
    assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn prepared_metadata_is_released_when_later_sample_admission_fails() {
    let memory = AudioMemory::default();
    let mut source = clip();
    source.metadata = crate::AudioClipMetadata::prepared_default(&memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), 0)
        .unwrap();
    assert!(matches!(
        memory.allocate_clip(128, None, || Ok(source)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
