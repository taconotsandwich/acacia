use super::*;

#[test]
fn reader_budget_rejects_before_io_and_failed_open_releases_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let missing = StreamSource::Path(directory.path().join("missing.wav"));
    let memory = AudioMemory::default();
    memory
        .set_limit(None, FILE_BUFFER_BYTES as u64 - 1)
        .unwrap();
    assert!(matches!(
        PreparedDecoder::new(
            AudioCodec::Wav,
            missing.clone(),
            Some((48_000, 1)),
            Some(&memory)
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, FILE_BUFFER_BYTES as u64).unwrap();
    let prepared =
        PreparedDecoder::new(AudioCodec::Wav, missing, Some((48_000, 1)), Some(&memory)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, FILE_BUFFER_BYTES as u64);
    assert!(prepared.open(ReadLimit::default()).is_err());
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
    assert_eq!(memory.usage(None).reserved_bytes, FILE_BUFFER_BYTES as u64);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
