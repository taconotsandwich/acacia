use super::*;
use crate::memory::AudioMemoryInternal;
use crate::{AudioCodec, AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::path::Path;

#[test]
fn shared_stream_paths_match_allocations_and_survive_the_last_clip() {
    for text in ["", "voice.wav", "a/longer/path/to/a/streaming/voice.wav"] {
        let memory = AudioMemory::default();
        let mut path = None;
        let created = measure_memory_operations(|| path = Some(Arc::<Path>::from(Path::new(text))));
        let path = path.unwrap();
        let bytes = path::storage_bytes(&path).unwrap();
        assert_eq!(bytes, created.allocated_bytes - created.deallocated_bytes);
        let mut clip = AudioClip::streaming(
            "unused".into(),
            AudioCodec::Wav,
            48_000,
            1,
            1,
            1.0 / 48_000.0,
        );
        let AudioClipData::Streaming {
            path: clip_path, ..
        } = &mut clip.data
        else {
            unreachable!()
        };
        *clip_path = path.clone();
        // A stream source holds its path as another `Arc<Path>` owner.
        let source = path.clone();
        let mut copy = None;
        let mut source_copy = None;
        let cloned = measure_memory_operations(|| {
            copy = Some(clip.clone());
            source_copy = Some(source.clone());
        });
        assert_eq!(cloned, MemoryOperations::default());
        memory.admit([&clip, copy.as_ref().unwrap()]).unwrap();
        let required =
            bytes + clip.metadata.storage_bytes().unwrap() + 2 * size_of::<Record>() as u64;
        assert_eq!(memory.usage(None).reserved_bytes, required);
        assert_eq!(memory.samples().resident_bytes(), 0);
        memory.set_limit(None, required).unwrap();
        assert_eq!(
            measure_memory_operations(|| {
                assert!(memory.prepare_path(&path).unwrap().is_none());
                memory.admit([&clip]).unwrap();
            }),
            MemoryOperations::default()
        );
        drop((clip, copy, path, source));
        assert_eq!(
            memory.usage(None).reserved_bytes,
            bytes + size_of::<Record>() as u64
        );
        drop(source_copy);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn pending_path_admission_reserves_before_allocating_and_rolls_back() {
    let memory = AudioMemory::default();
    let path: Arc<Path> = Path::new("unopened.wav").into();
    let bytes = path::storage_bytes(&path).unwrap() + size_of::<Record>() as u64;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes - 1)
        .unwrap();
    assert_eq!(
        measure_memory_operations(|| {
            assert!(matches!(
                memory.prepare_path(&path),
                Err(AudioError::MemoryBudget { .. })
            ));
        }),
        MemoryOperations::default()
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes)
        .unwrap();
    let mut pending = None;
    assert_eq!(
        measure_memory_operations(|| {
            pending = memory.prepare_path(&path).unwrap();
        }),
        MemoryOperations::default()
    );
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(pending);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn interleaved_path_admissions_publish_one_record() {
    let memory = AudioMemory::default();
    let path: Arc<Path> = Path::new("shared.wav").into();
    let bytes = path::storage_bytes(&path).unwrap() + size_of::<Record>() as u64;
    let first = memory.prepare_path(&path).unwrap().unwrap();
    let second = memory.prepare_path(&path).unwrap().unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 2 * bytes);
    memory.finish_path(first);
    assert_eq!(
        measure_memory_operations(|| memory.finish_path(second)),
        MemoryOperations::default()
    );
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(path);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
