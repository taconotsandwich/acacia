use super::*;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn chunk_bytes() -> u32 {
    crate::stream::buffers::default_read_chunk_bytes()
}

#[test]
fn reader_budget_rejects_before_io_and_failed_open_releases_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let missing = StreamSource::Path(directory.path().join("missing.wav").into());
    let memory = AudioMemory::default();
    let prepared = PreparedDecoder::new(AudioCodec::Wav, missing.clone(), Some((48_000, 1)), Some(&memory)).unwrap();
    let required = memory.usage(None).reserved_bytes;
    assert!(required > FILE_BUFFER_BYTES as u64);
    drop(prepared);
    let path_storage = memory.usage(None).reserved_bytes;
    assert!(path_storage > 0);
    memory.set_limit(None, required - 1).unwrap();
    let source = missing.clone();
    let refused = measure_memory_operations(|| {
        assert!(matches!(
            PreparedDecoder::new(AudioCodec::Wav, source, Some((48_000, 1)), Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(refused.allocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, path_storage);
    memory.set_limit(None, required).unwrap();
    let prepared = PreparedDecoder::new(AudioCodec::Wav, missing, Some((48_000, 1)), Some(&memory)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, required);
    assert!(prepared.open(chunk_bytes()).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn dropping_a_prepared_decoder_releases_its_unopened_reader_capacity() {
    let memory = AudioMemory::default();
    let prepared = PreparedDecoder::new(
        AudioCodec::Wav,
        StreamSource::Path(std::path::Path::new("unopened.wav").into()),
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
        prepared = Some(PreparedDecoder::new(AudioCodec::Wav, source, Some((48_000, 1)), Some(&memory)).unwrap());
    });
    let prepared = prepared.unwrap();
    let retained = created.allocated_bytes - created.deallocated_bytes;
    assert!(retained > 0);
    let reserved = memory.usage(None).reserved_bytes;
    assert!(reserved > retained);
    memory.set_limit(None, reserved).unwrap();
    let control = prepared.read_limit();
    let changed = measure_memory_operations(|| control.set(256));
    assert_eq!(changed, MemoryOperations::default());
    assert!(prepared.open(512).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(control);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn wav_decoder_objects_match_live_allocations_and_admit_before_open() {
    let mut encoded = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut encoded,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    writer.write_sample(0.25_f32).unwrap();
    writer.write_sample(-0.5_f32).unwrap();
    writer.finalize().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), encoded.get_ref()).unwrap();
    let sources = [
        StreamSource::Bytes(encoded.into_inner().into()),
        StreamSource::Path(file.path().into()),
    ];
    for source in sources {
        let memory = AudioMemory::default();
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        if let StreamSource::Path(path) = &source {
            let prepared = memory.prepare_path(path).unwrap().unwrap();
            memory.finish_path(prepared);
        }
        let path_storage = memory.usage(None).reserved_bytes;
        let mut decoder = None;
        let created = measure_memory_operations(|| {
            decoder = Some(
                PreparedDecoder::new(AudioCodec::Wav, source.clone(), Some((48_000, 1)), Some(&memory))
                    .unwrap()
                    .open(chunk_bytes())
                    .unwrap(),
            );
        });
        let mut decoder = decoder.unwrap();
        let retained = created.allocated_bytes - created.deallocated_bytes;
        assert!(retained > 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained + path_storage);
        let required = memory.usage(None).peak_bytes;
        let required_streams = memory.usage(Some(AudioMemoryCategory::Streams)).peak_bytes;
        let mut samples = [0.0; 2];
        let rendered = measure_memory_operations(|| {
            assert_eq!(decoder.decode(&mut samples, 2).unwrap(), 2);
            assert_eq!(samples, [0.25, -0.5]);
            assert_eq!(decoder.seek(0).unwrap(), 0);
            assert_eq!(decoder.decode(&mut samples[..1], 1).unwrap(), 1);
            assert_eq!(samples[0], 0.25);
        });
        assert_eq!(rendered, MemoryOperations::default());
        drop(decoder);
        assert_eq!(memory.usage(None).reserved_bytes, path_storage);

        for category in [None, Some(AudioMemoryCategory::Streams)] {
            let required = if category.is_some() { required_streams } else { required };
            memory.set_limit(category, required - 1).unwrap();
            let refused_source = source.clone();
            let refused = measure_memory_operations(|| {
                assert!(matches!(
                    PreparedDecoder::new(AudioCodec::Wav, refused_source, Some((48_000, 1)), Some(&memory),),
                    Err(AudioError::MemoryBudget { .. })
                ));
            });
            assert_eq!(refused.allocations, 0);
            assert_eq!(memory.usage(None).reserved_bytes, path_storage);
            memory.set_limit(category, required).unwrap();
            let decoder = PreparedDecoder::new(AudioCodec::Wav, source.clone(), Some((48_000, 1)), Some(&memory))
                .unwrap()
                .open(chunk_bytes())
                .unwrap();
            assert_eq!(memory.usage(None).reserved_bytes, retained + path_storage);
            drop(decoder);
            assert_eq!(memory.usage(None).reserved_bytes, path_storage);
            memory.set_limit(category, u64::MAX).unwrap();
        }
        drop(source);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[cfg(feature = "opus")]
#[test]
fn opus_admission_grows_by_a_decoded_frame_buffer_per_channel() {
    let memory = AudioMemory::default();
    let source = StreamSource::Bytes(std::sync::Arc::from([]));
    let reserved = |channels| {
        let prepared = PreparedDecoder::new(
            AudioCodec::Opus,
            source.clone(),
            Some((48_000, channels)),
            Some(&memory),
        )
        .unwrap();
        let bytes = memory.usage(None).reserved_bytes;
        drop(prepared);
        bytes
    };
    let mono = reserved(1);
    let stereo = reserved(2);
    // The decoder holds one longest Opus frame of `f32` samples per channel.
    let frame_buffer = (crate::stream::opus::MAX_FRAME_SAMPLES * size_of::<f32>()) as u64;
    assert!(stereo >= mono + frame_buffer, "mono {mono}, stereo {stereo}");
}
