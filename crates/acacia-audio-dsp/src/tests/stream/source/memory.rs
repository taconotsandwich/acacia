use super::*;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

#[test]
fn shared_read_limit_refuses_before_allocating_and_keeps_its_final_reader_owner() {
    for category in [None, Some(AudioMemoryCategory::Streams)] {
        let memory = AudioMemory::default();
        memory.set_limit(category, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                ReadLimit::new(256, Some(&memory)),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }

    let memory = AudioMemory::default();
    // Initialize the owner's platform mutex before measuring this control.
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut limit = None;
    let created = measure_memory_operations(|| {
        limit = Some(ReadLimit::new(256, Some(&memory)).unwrap());
    });
    let limit = limit.unwrap();
    let retained = created.allocated_bytes - created.deallocated_bytes;
    assert!(retained > 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, retained).unwrap();
    let copied = measure_memory_operations(|| {
        let copy = limit.clone();
        copy.set(512);
    });
    assert_eq!(copied, MemoryOperations::default());

    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), [0_u8; 1024]).unwrap();
    let source = DecoderSource::new(StreamSource::Path(file.path().into()), limit.clone());
    let mut first = source.open().unwrap();
    let second = source.open().unwrap();
    drop((source, limit));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    let mut samples = [1_u8; 16];
    first.read_exact(&mut samples).unwrap();
    assert_eq!(samples, [0; 16]);
    drop(first);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(second);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn metadata_reader_storage_covers_control_and_buffer_allocations_without_path_copies() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), [0_u8; 16]).unwrap();
    for source in [
        StreamSource::Bytes(Arc::from([0_u8; 16])),
        StreamSource::Path(file.path().into()),
    ] {
        let mut reader = None;
        let created = measure_memory_operations(|| reader = Some(source.open().unwrap()));
        let live = created.allocated_bytes - created.deallocated_bytes;
        let preparation = source.reader_storage_bytes(true) + ReadLimit::storage_bytes();
        let transient = if matches!(source, StreamSource::Bytes(_)) {
            ReadLimit::storage_bytes()
        } else {
            0
        };
        assert_eq!(live, (preparation - transient) as u64);
        let released = measure_memory_operations(|| drop(reader));
        assert_eq!(released.deallocated_bytes, live);
    }
}
