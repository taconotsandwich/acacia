use super::*;

#[test]
fn file_decoding_reports_io_and_memory_decoding_does_not() {
    let StreamSource::Bytes(bytes) = source(8192, 48_000) else {
        unreachable!()
    };
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), &bytes).unwrap();
    for from_file in [false, true] {
        let diagnostics = AudioDiagnostics::default();
        let mut set = StreamSet::new(1, diagnostics.clone());
        let count = Arc::new(AtomicUsize::new(0));
        let (producer, consumer) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
        set.open(StreamRequest {
            restart: None,
            decode_frames: 1024,
            source: if from_file {
                StreamSource::Path(file.path().into())
            } else {
                StreamSource::Bytes(bytes.clone())
            },
            codec: AudioCodec::Wav,
            source_rate: 48_000,
            start_frame: 0,
            looping: false,
            loop_region: None,
            release: None,
            producer,
            permit: StreamPermit::acquire(&count, 1).unwrap(),
        });
        let mut source = consumer.claim();
        let mut output = Vec::new();
        for _ in 0..128 {
            while set.pump_round(false) > 0 {}
            let mut block = [0.0; 1024];
            let read = source.read_interleaved(&mut block, 1024);
            output.extend_from_slice(&block[..read.frames_read]);
            if read.status == StreamingReadStatus::Ended {
                break;
            }
        }
        assert_eq!(output.len(), 8192);
        for (index, sample) in output.iter().enumerate() {
            assert_eq!(*sample, index as f32 / 8192.0);
        }
        let cost = diagnostics.snapshot();
        if from_file {
            assert!(cost.stream_io_calls > 0);
            assert!(cost.stream_io_bytes >= bytes.len() as u64);
            assert!(cost.stream_max_micros >= cost.stream_io_max_micros);
        } else {
            assert_eq!(cost.stream_io_calls, 0);
            assert_eq!(cost.stream_io_bytes, 0);
            assert_eq!(cost.stream_io_avg_micros, 0);
            assert_eq!(cost.stream_io_max_micros, 0);
            assert_eq!(cost.stream_avg_micros, cost.stream_processing_avg_micros);
        }
        assert!(cost.stream_max_micros >= cost.stream_processing_max_micros);
    }
}
