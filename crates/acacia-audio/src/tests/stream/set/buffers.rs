use super::*;

fn configured_stream(
    set: &mut StreamSet,
    count: &Arc<AtomicUsize>,
    decode_frames: usize,
    rate: u32,
) -> StreamingVoiceConsumer {
    let (producer, consumer) = streaming_voice_with_latency(48_000, 1, 1000).unwrap();
    set.open(StreamRequest {
        restart: None,
        decode_frames,
        source: source(48_000, rate),
        codec: AudioCodec::Wav,
        source_rate: rate,
        start_frame: 0,
        looping: false,
        loop_region: None,
        release: None,
        producer,
        permit: StreamPermit::acquire(count, 2).unwrap(),
    });
    consumer
}

#[test]
fn worker_round_honors_each_streams_decode_quantum_without_starving_its_neighbor() {
    let count = Arc::new(AtomicUsize::new(0));
    let mut set = StreamSet::new(2, AudioDiagnostics::default());
    let small = configured_stream(&mut set, &count, 128, 48_000);
    let large = configured_stream(&mut set, &count, 4096, 48_000);
    assert_eq!(set.pump_round(), 128 + 4096);
    assert_eq!(small.monitor().buffered_frames(), 128);
    assert_eq!(large.monitor().buffered_frames(), 4096);
    assert_eq!(set.pump_round(), 128 + 4096);
    assert_eq!(small.monitor().buffered_frames(), 256);
    assert_eq!(large.monitor().buffered_frames(), 8192);
}

#[test]
fn small_and_large_refills_preserve_resampled_duration_and_pcm() {
    for decode_frames in [128, 1024, 16_384] {
        for rate in [8_000, 44_100, 192_000] {
            let count = Arc::new(AtomicUsize::new(0));
            let mut set = StreamSet::new(1, AudioDiagnostics::default());
            let consumer = configured_stream(&mut set, &count, decode_frames, rate);
            let mut stream = consumer.claim();
            let expected = (48_000_u64 * 48_000).div_ceil(u64::from(rate)) as usize;
            let mut output = Vec::new();
            let mut ended = false;
            for _ in 0..10_000 {
                set.pump_round();
                let mut buffer = [0.0; 333];
                let read = stream.read_interleaved(&mut buffer, 333);
                output.extend_from_slice(&buffer[..read.frames_read]);
                if read.status == StreamingReadStatus::Ended {
                    ended = true;
                    break;
                }
            }
            assert!(ended, "refill {decode_frames}, rate {rate} stalled");
            assert_eq!(
                output.len(),
                expected,
                "refill {decode_frames}, rate {rate}"
            );
            for (index, sample) in output.into_iter().enumerate() {
                assert!(sample.is_finite());
                let position = index as f64 * f64::from(rate) / 48_000.0;
                if (64.0..47_936.0).contains(&position) {
                    assert!((sample - (position / 48_000.0) as f32).abs() < 1e-5);
                }
            }
        }
    }
}
