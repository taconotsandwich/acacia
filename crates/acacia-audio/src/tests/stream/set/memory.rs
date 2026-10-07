use super::*;

#[test]
fn insufficient_resize_headroom_preserves_all_decoders_and_release_tails() {
    let memory = crate::AudioMemory::default();
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(2, diagnostics.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let mut consumers = Vec::new();
    for tail in [false, true] {
        let (producer, consumer) = crate::voice::stream::streaming_voice_with_capacity(
            1000,
            1,
            100,
            100,
            None,
            Some(&memory),
        )
        .unwrap();
        consumers.push(consumer);
        let release = if tail {
            let (producer, consumer) = crate::voice::stream::streaming_voice_with_capacity(
                1000,
                1,
                100,
                100,
                None,
                Some(&memory),
            )
            .unwrap();
            consumers.push(consumer);
            Some(producer)
        } else {
            None
        };
        set.open(StreamRequest {
            restart: None,
            buffers: crate::StreamBufferOptions {
                ring_ms: 100,
                decode_frames: 128,
                prebuffer_percent: 0,
                refill_percent: 100,
                ..Default::default()
            },
            source: source(2048, 1000),
            codec: AudioCodec::Wav,
            source_rate: 1000,
            start_frame: 0,
            looping: false,
            loop_region: tail.then_some(0..1024),
            release,
            producer,
            permit: StreamPermit::acquire(&count, 2).unwrap(),
        });
    }
    set.pump_round(false);
    let before = diagnostics.stream_buffers();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained + 2 * 200 * 4).unwrap();
    assert!(matches!(
        set.configure_buffers(crate::StreamBufferOptions {
            ring_ms: 200,
            decode_frames: 128,
            prebuffer_percent: 0,
            ..Default::default()
        }),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(diagnostics.stream_buffers(), before);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    for (index, consumer) in consumers.into_iter().enumerate() {
        assert_eq!(consumer.monitor().capacity_frames(), 100);
        let mut stream = consumer.claim();
        let mut output = [0.0; 8];
        assert_eq!(stream.read_interleaved(&mut output, 8).frames_read, 8);
        let start = if index == 2 { 1024 } else { 0 };
        for (frame, sample) in output.into_iter().enumerate() {
            assert_eq!(sample, (start + frame) as f32 / 2048.0);
        }
    }
    set.clear();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
