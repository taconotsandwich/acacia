use super::*;

fn consume(
    stream: &mut crate::voice::stream::StreamingVoiceSource,
    position: usize,
    requested: usize,
    available: usize,
) -> StreamingReadStatus {
    let mut output = [f32::NAN; 64];
    let mut status = StreamingReadStatus::Running;
    let operations = measure_memory_operations(|| {
        let read = stream.read_interleaved(&mut output[..requested], requested);
        assert_eq!(read.frames_read, available);
        assert!(!read.generation_changed);
        status = read.status;
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for (index, sample) in output[..requested].iter().enumerate() {
        let expected = if index < available {
            (position + index) as f32 / 512.0
        } else {
            0.0
        };
        assert_eq!(*sample, expected);
    }
    status
}

#[test]
fn delayed_refills_preserve_source_frames_and_count_only_post_priming_gaps() {
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(
        1,
        diagnostics.clone(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let (producer, consumer) = streaming_voice_with_latency(1000, 1, 64).unwrap();
    set.open(
        StreamRequest {
            restart: None,
            buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
                ring_ms: 64,
                decode_frames: 128,
                refill_percent: 100,
                prebuffer_percent: 50,
                ..Default::default()
            },
            source: source(512, 1000),
            codec: AudioCodec::Wav,
            source_rate: 1000,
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
    let monitor = consumer.monitor();
    let mut stream = consumer.claim();

    // Deterministic worker availability: a slow first fill, a complete pause,
    // and later bursts. No wall-clock timing assumption enters this scenario.
    assert_eq!(set.pump(31, false), 31);
    for _ in 0..9 {
        assert!(!stream.is_primed());
        consume(&mut stream, 0, 16, 0);
    }
    assert_eq!(stream.underrun_frames(), 0);
    assert_eq!(monitor.cursor().unwrap().consumed_frames, 0);
    assert_eq!(set.pump(1, false), 1);
    assert!(stream.is_primed());
    consume(&mut stream, 0, 16, 16);
    consume(&mut stream, 16, 16, 16);
    for _ in 0..2 {
        assert_eq!(
            consume(&mut stream, 32, 16, 0),
            StreamingReadStatus::Running
        );
    }
    assert_eq!(stream.underrun_frames(), 32);

    assert_eq!(set.pump_round(false), 64);
    consume(&mut stream, 32, 48, 48);
    consume(&mut stream, 80, 32, 16);
    assert_eq!(stream.underrun_frames(), 48);
    let mut position = 96;
    while position < 512 {
        let available = (512 - position).min(64);
        assert_eq!(set.pump_round(false), available);
        assert_eq!(monitor.buffered_frames(), available);
        assert_eq!(set.pump_round(false), 0);
        let status = consume(&mut stream, position, 64, available);
        position += available;
        assert_eq!(
            status,
            if position == 512 {
                StreamingReadStatus::Ended
            } else {
                StreamingReadStatus::Running
            }
        );
    }
    assert_eq!(monitor.cursor().unwrap().consumed_frames, 512);
    assert_eq!(stream.underrun_frames(), 48);
    assert_eq!(diagnostics.stream_buffers().decoded_frames, 512);
    assert_eq!(diagnostics.stream_buffers().capacity_frames, 64);
    drop(stream);
    drop(monitor);
    set.pump_round(false);
    assert_eq!(count.load(Ordering::Acquire), 0);
    assert_eq!(diagnostics.stream_buffers().active_decoders, 0);
}
