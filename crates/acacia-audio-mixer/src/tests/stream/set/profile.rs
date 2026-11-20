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
        let mut set = StreamSet::new(
            1,
            diagnostics.clone(),
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let (producer, consumer) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
        set.open(
            StreamRequest {
                restart: None,
                buffers: crate::StreamBufferOptions {
                    decode_frames: 1024,
                    ..Default::default()
                },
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
            }
            .prepare()
            .unwrap(),
        );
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

#[test]
fn resetting_between_decoder_open_and_refill_preserves_counters_but_discards_old_time() {
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(
        1,
        diagnostics.clone(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let consumer = enqueue(&mut set, &count, 64, 48_000, false, 0);
    let mut source = consumer.claim();
    // Model a completed slow open awaiting publication, without sleeping.
    set.pending_open_cost = Duration::from_secs(50);
    set.pending_open_io = IoCost {
        elapsed: Duration::from_secs(20),
        calls: 7,
        bytes: 33,
        max_read_bytes: 0,
    };
    diagnostics.reset_costs();
    let started = std::time::Instant::now();
    assert_eq!(set.pump(0, false), 0);
    let whole_call_micros = started.elapsed().as_micros() + 1;
    let value = diagnostics.snapshot();
    assert_eq!((value.stream_window, value.stream_measurements), (1, 1));
    assert!(u128::from(value.stream_max_micros) <= whole_call_micros);
    assert_eq!(value.stream_io_max_micros, 0);
    assert_eq!(value.stream_processing_max_micros, value.stream_max_micros);
    assert_eq!((value.stream_io_calls, value.stream_io_bytes), (7, 33));
    assert_eq!(set.pump_round(false), 64);
    let mut output = [0.0; 64];
    let read = source.read_interleaved(&mut output, 64);
    assert_eq!(read.frames_read, 64);
    assert_eq!(output, std::array::from_fn(|frame| frame as f32 / 64.0));
}

#[cfg(any(feature = "flac", feature = "mp3"))]
#[test]
fn symphonia_file_decoding_and_seeking_report_io_separately_from_memory() {
    let fixtures: &[(AudioCodec, &[u8])] = &[
        #[cfg(feature = "flac")]
        (
            AudioCodec::Flac,
            include_bytes!("../../../../../acacia-audio-dsp/src/tests/stream/fixtures/tone.flac"),
        ),
        #[cfg(feature = "mp3")]
        (
            AudioCodec::Mp3,
            include_bytes!(
                "../../../../../acacia-audio-dsp/src/tests/stream/fixtures/tone-vbr-id3.mp3"
            ),
        ),
    ];
    for &(codec, bytes) in fixtures {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        let mut reference = None;
        for from_file in [false, true] {
            let diagnostics = AudioDiagnostics::default();
            let mut set = StreamSet::new(
                1,
                diagnostics.clone(),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap();
            let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
            let (producer, consumer) = streaming_voice_with_latency(44_100, 2, 100).unwrap();
            set.open(
                StreamRequest {
                    restart: None,
                    buffers: crate::StreamBufferOptions {
                        decode_frames: 1024,
                        ..Default::default()
                    },
                    source: if from_file {
                        StreamSource::Path(file.path().into())
                    } else {
                        StreamSource::Bytes(bytes.into())
                    },
                    codec,
                    source_rate: 44_100,
                    start_frame: 12_345,
                    looping: false,
                    loop_region: None,
                    release: None,
                    producer,
                    permit: StreamPermit::acquire(&count, 1).unwrap(),
                }
                .prepare()
                .unwrap(),
            );
            let mut source = consumer.claim();
            let mut pcm = Vec::new();
            for _ in 0..128 {
                while set.pump_round(false) > 0 {}
                let mut block = [0.0; 2048];
                let read = source.read_interleaved(&mut block, 1024);
                pcm.extend_from_slice(&block[..read.frames_read * 2]);
                if read.status == StreamingReadStatus::Ended {
                    break;
                }
            }
            assert_eq!(pcm.len(), (22_050 - 12_345) * 2, "{codec:?}");
            let cost = diagnostics.snapshot();
            if from_file {
                assert_eq!(Some(pcm), reference, "{codec:?}");
                assert!(
                    cost.stream_io_calls > 0,
                    "{codec:?} file I/O was not measured"
                );
                assert!(
                    cost.stream_io_bytes > 0,
                    "{codec:?} read bytes were not measured"
                );
                assert!(cost.stream_max_micros >= cost.stream_io_max_micros);
            } else {
                reference = Some(pcm);
                assert_eq!((cost.stream_io_calls, cost.stream_io_bytes), (0, 0));
                assert_eq!(cost.stream_avg_micros, cost.stream_processing_avg_micros);
            }
        }
    }
}
