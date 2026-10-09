use super::*;
use crate::test_allocation::{MemoryOperations, measure_memory_operations};

fn chunk_bytes() -> u32 {
    crate::stream::buffers::default_read_chunk_bytes()
}

#[test]
fn reader_budget_rejects_before_io_and_failed_open_releases_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let missing = StreamSource::Path(directory.path().join("missing.wav"));
    let memory = AudioMemory::default();
    let prepared = PreparedDecoder::new(
        AudioCodec::Wav,
        missing.clone(),
        Some((48_000, 1)),
        Some(&memory),
    )
    .unwrap();
    let required = memory.usage(None).reserved_bytes;
    assert!(required > FILE_BUFFER_BYTES as u64);
    drop(prepared);
    memory.set_limit(None, required - 1).unwrap();
    let source = missing.clone();
    let refused = measure_memory_operations(|| {
        assert!(matches!(
            PreparedDecoder::new(AudioCodec::Wav, source, Some((48_000, 1)), Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(refused.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, required).unwrap();
    let prepared =
        PreparedDecoder::new(AudioCodec::Wav, missing, Some((48_000, 1)), Some(&memory)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, required);
    assert!(prepared.open(chunk_bytes()).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn dropping_a_prepared_decoder_releases_its_unopened_reader_capacity() {
    let memory = AudioMemory::default();
    let prepared = PreparedDecoder::new(
        AudioCodec::Wav,
        StreamSource::Path("unopened.wav".into()),
        Some((48_000, 1)),
        Some(&memory),
    )
    .unwrap();
    assert!(memory.usage(None).reserved_bytes > FILE_BUFFER_BYTES as u64);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn decoder_preparation_admits_its_live_read_limit_and_retains_external_controls() {
    let memory = AudioMemory::default();
    // Initialize the owner's platform mutex before measuring this control.
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let source = StreamSource::Bytes(std::sync::Arc::from([]));
    let mut prepared = None;
    let created = measure_memory_operations(|| {
        prepared = Some(
            PreparedDecoder::new(AudioCodec::Wav, source, Some((48_000, 1)), Some(&memory))
                .unwrap(),
        );
    });
    let prepared = prepared.unwrap();
    let retained = created.allocated_bytes - created.deallocated_bytes;
    assert!(retained > 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, retained).unwrap();
    let control = prepared.read_limit();
    let changed = measure_memory_operations(|| control.set(256));
    assert_eq!(changed, MemoryOperations::default());
    assert!(prepared.open(512).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
