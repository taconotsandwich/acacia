use super::*;

fn options(ring_ms: u32) -> crate::StreamBufferOptions {
    crate::StreamBufferOptions {
        ring_ms,
        decode_frames: 128,
        refill_percent: 100,
        prebuffer_percent: 100,
    }
}

fn read_exact(source: &mut crate::voice::stream::StreamingVoiceSource, start: usize, count: usize) {
    let mut output = vec![0.0; count];
    let memory = measure_memory_operations(|| {
        let read = source.read_interleaved(&mut output, count);
        assert_eq!(read.frames_read, count);
        assert!(!read.generation_changed);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(
        output,
        (start..start + count)
            .map(|frame| frame as f32 / 2048.0)
            .collect::<Vec<_>>()
    );
}

#[test]
fn shrinking_a_live_encoded_stream_waits_for_unread_pcm_and_preserves_every_frame() {
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(1, diagnostics.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let consumer = enqueue(&mut set, &count, 2048, 1000, false, 0);
    let monitor = consumer.monitor();
    let mut stream = consumer.claim();
    assert_eq!(set.pump_round(false), 50);
    set.configure_buffers(options(10)).unwrap();
    for _ in 0..4 {
        assert_eq!(set.pump_round(false), 0);
    }
    let waiting = diagnostics.stream_buffers();
    assert_eq!((waiting.active_decoders, waiting.pending_decoders), (1, 1));
    assert_eq!(
        (
            waiting.buffered_frames,
            waiting.capacity_frames,
            waiting.requested_capacity_frames
        ),
        (50, 100, 10)
    );
    read_exact(&mut stream, 0, 45);
    assert_eq!(set.pump_round(false), 5);
    assert_eq!(monitor.capacity_frames(), 10);
    assert_eq!(diagnostics.stream_buffers().pending_decoders, 1);
    read_exact(&mut stream, 45, 10);
    assert_eq!(set.pump_round(false), 10);
    assert_eq!(diagnostics.stream_buffers().pending_decoders, 0);

    set.configure_buffers(options(23)).unwrap();
    assert_eq!(monitor.capacity_frames(), 23);
    let mut position = 55;
    while position < 2048 {
        while set.pump_round(false) > 0 {}
        let frames = 7.min(2048 - position);
        read_exact(&mut stream, position, frames);
        position += frames;
    }
    assert_eq!(monitor.cursor().unwrap().consumed_frames, 2048);
    assert_eq!(stream.underrun_frames(), 0);
    set.pump_round(false);
    let finished = diagnostics.stream_buffers();
    assert_eq!(finished.decoded_frames, 2048);
    assert!(finished.refill_count > 1);
    assert_eq!(
        (finished.buffered_frames, finished.pending_decoders),
        (0, 0)
    );
    drop(stream);
    drop(monitor);
    set.pump_round(false);
    let cleared = diagnostics.stream_buffers();
    assert_eq!(
        (
            cleared.active_decoders,
            cleared.capacity_frames,
            cleared.requested_capacity_frames
        ),
        (0, 0, 0)
    );
    assert_eq!(cleared.decoded_frames, 2048);
    assert_eq!(count.load(Ordering::Acquire), 0);
}

#[test]
fn superseding_an_unacknowledged_grow_with_a_shrink_does_not_deadlock_priming() {
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(1, diagnostics.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let consumer = enqueue(&mut set, &count, 2048, 1000, false, 0);
    let mut stream = consumer.claim();
    set.configure_buffers(options(200)).unwrap();
    set.configure_buffers(options(5)).unwrap();
    assert!(!stream.is_primed());
    assert_eq!(set.pump_round(false), 5);
    assert_eq!(set.pump_round(false), 0);
    assert!(stream.is_primed());
    assert_eq!(diagnostics.stream_buffers().pending_decoders, 1);
    read_exact(&mut stream, 0, 5);
    assert_eq!(set.pump_round(false), 5);
    read_exact(&mut stream, 5, 5);
    set.pump_round(false);
    let status = diagnostics.stream_buffers();
    assert_eq!(
        (
            status.pending_decoders,
            status.capacity_frames,
            status.requested_capacity_frames
        ),
        (0, 5, 5)
    );
    assert_eq!(stream.underrun_frames(), 0);
}

#[test]
fn invalid_live_policy_leaves_all_decoders_and_their_pcm_unchanged() {
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(2, diagnostics.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let first = super::buffers::configured_stream(&mut set, &count, 128, 1000);
    let second = super::buffers::configured_stream(&mut set, &count, 256, 1000);
    set.pump_round(false);
    let before = diagnostics.stream_buffers();
    assert!(
        set.configure_buffers(crate::StreamBufferOptions {
            prebuffer_percent: 101,
            ..options(5)
        })
        .is_err()
    );
    assert_eq!(diagnostics.stream_buffers(), before);
    assert_eq!(first.monitor().buffered_frames(), 128);
    assert_eq!(second.monitor().buffered_frames(), 256);
    assert_eq!(
        (
            first.monitor().capacity_frames(),
            second.monitor().capacity_frames()
        ),
        (1000, 1000)
    );
}
