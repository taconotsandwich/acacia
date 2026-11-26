use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn frames(start: usize, end: usize, channels: usize) -> Vec<f32> {
    (start..end)
        .flat_map(|frame| (0..channels).map(move |channel| (frame * channels + channel) as f32))
        .collect()
}

fn read(source: &mut StreamingVoiceSource, frames: usize, expected: &[f32]) {
    let mut output = vec![0.0; frames * usize::from(source.channels())];
    let operations = measure_memory_operations(|| {
        let result = source.read_interleaved(&mut output, frames);
        assert_eq!(result.frames_read, frames);
        assert!(!result.generation_changed);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(output, expected);
}

#[test]
fn wrapped_growth_and_shrink_preserve_order_and_cursor_without_callback_reclamation() {
    for channels in [1, 2, 12, 64] {
        let (mut producer, consumer) = streaming_voice_with_latency(1000, channels, 8).unwrap();
        let monitor = consumer.monitor();
        let mut source = consumer.claim();
        let channels = usize::from(channels);
        assert_eq!(producer.write_interleaved(&frames(0, 6, channels)), 6);
        read(&mut source, 5, &frames(0, 5, channels));
        assert_eq!(producer.write_interleaved(&frames(6, 11, channels)), 5);
        assert!(producer.try_resize_buffer(12).unwrap());
        assert_eq!(monitor.capacity_frames(), 12);
        assert_eq!(producer.write_interleaved(&frames(11, 17, channels)), 6);
        assert!(!producer.try_resize_buffer(20).unwrap());
        read(&mut source, 8, &frames(5, 13, channels));
        assert!(!producer.try_resize_buffer(3).unwrap());
        assert_eq!(producer.capacity_frames(), 12);
        assert!(producer.try_resize_buffer(4).unwrap());
        read(&mut source, 4, &frames(13, 17, channels));
        assert_eq!(producer.cursor().unwrap().consumed_frames, 17);
        assert_eq!(producer.generation(), 1);
        assert_eq!(producer.underrun_frames(), 0);
    }
}

#[test]
fn replacement_during_a_bulk_read_keeps_the_old_publication_limit() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 8).unwrap();
    let mut source = consumer.claim();
    producer.write_interleaved(&frames(0, 8, 1));
    let mut output = [0.0; 8];
    let result = source.read_interleaved_with_test_hook(&mut output, 8, || {
        assert!(producer.try_resize_buffer(16).unwrap());
        assert_eq!(producer.write_interleaved(&frames(8, 16, 1)), 8);
        producer.finish();
    });
    assert_eq!(result.frames_read, 8);
    assert_eq!(result.status, StreamingReadStatus::Running);
    assert_eq!(&output, frames(0, 8, 1).as_slice());
    read(&mut source, 8, &frames(8, 16, 1));
    assert_eq!(
        source
            .ring
            .consumer_ended_generation
            .load(Ordering::Acquire),
        1
    );
}

#[test]
fn a_resize_before_claim_and_producer_drop_keep_storage_alive() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 8).unwrap();
    let old = Arc::downgrade(&producer.buffer);
    producer.write_interleaved(&frames(0, 6, 1));
    assert!(producer.try_resize_buffer(16).unwrap());
    let new = Arc::downgrade(&producer.buffer);
    producer.write_interleaved(&frames(6, 14, 1));
    producer.finish();
    drop(producer);
    let mut source = None;
    let operations = measure_memory_operations(|| source = Some(consumer.claim()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut source = source.unwrap();
    read(&mut source, 14, &frames(0, 14, 1));
    assert!(old.upgrade().is_some());
    assert!(new.upgrade().is_some());
    drop(source);
    assert!(old.upgrade().is_none());
    assert!(new.upgrade().is_none());
}

#[test]
fn flush_after_replacement_discards_old_generation_and_uses_new_storage() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 8).unwrap();
    let mut source = consumer.claim();
    producer.write_interleaved(&frames(0, 8, 1));
    assert!(producer.try_resize_buffer(16).unwrap());
    producer.write_interleaved(&frames(8, 16, 1));
    assert_eq!(producer.flush(), 2);
    producer.write_interleaved(&frames(100, 113, 1));
    producer.finish();
    let mut output = [0.0; 16];
    let result = source.read_interleaved(&mut output, 16);
    assert_eq!(result.frames_read, 13);
    assert!(result.generation_changed);
    assert_eq!(result.status, StreamingReadStatus::Ended);
    assert_eq!(&output[..13], frames(100, 113, 1).as_slice());
    assert_eq!(&output[13..], &[0.0; 3]);
    assert_eq!(producer.cursor().unwrap().consumed_frames, 13);
}

#[test]
fn replacement_preserves_decoded_lookahead_and_reclaims_only_on_the_producer() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 8).unwrap();
    let mut source = consumer.claim();
    let old = Arc::downgrade(&producer.buffer);
    producer.write_interleaved(&frames(0, 8, 1));
    assert_eq!(source.pull_resample_input(6).frames_read, 6);
    source.discard_resample_input(2);
    assert!(producer.try_resize_buffer(16).unwrap());
    producer.write_interleaved(&frames(8, 16, 1));
    let operations = measure_memory_operations(|| {
        assert_eq!(source.synchronize_resample_generation(), Some(false));
        assert_eq!(source.pull_resample_input(8).frames_read, 4);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(source.resample_input(), frames(2, 10, 1));
    assert!(old.upgrade().is_some());
    producer.write_interleaved(&[]);
    assert!(old.upgrade().is_none());
    assert_eq!(producer.cursor().unwrap().consumed_frames, 2);
}

#[test]
fn invalid_capacities_leave_buffer_and_pcm_unchanged() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 2, 8).unwrap();
    let mut source = consumer.claim();
    producer.write_interleaved(&frames(0, 8, 2));
    assert!(producer.try_resize_buffer(0).is_err());
    assert!(producer.try_resize_buffer(usize::MAX).is_err());
    assert_eq!(producer.capacity_frames(), 8);
    read(&mut source, 8, &frames(0, 8, 2));
}

#[test]
fn a_smaller_buffer_can_prime_already_queued_pcm() {
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 1, 100).unwrap();
    let mut source = consumer.claim();
    producer.write_interleaved(&[0.25]);
    assert!(!source.is_primed());
    assert!(producer.try_resize_buffer(4).unwrap());
    assert!(source.is_primed());
    read(&mut source, 1, &[0.25]);
}

#[test]
fn concurrent_resizing_and_consumption_preserve_every_channel_and_frame() {
    const FRAMES: usize = 16_384;
    const CHANNELS: usize = 2;
    let (mut producer, consumer) = streaming_voice_with_latency(1000, 2, 64).unwrap();
    let input = frames(0, FRAMES, CHANNELS);
    std::thread::scope(|scope| {
        let reader = scope.spawn(move || {
            let mut source = consumer.claim();
            let mut output = [0.0; 62];
            let mut consumed = 0;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                assert!(std::time::Instant::now() < deadline);
                let result = source.read_interleaved(&mut output, 31);
                for frame in 0..result.frames_read {
                    for channel in 0..CHANNELS {
                        assert_eq!(
                            output[frame * CHANNELS + channel],
                            ((consumed + frame) * CHANNELS + channel) as f32
                        );
                    }
                }
                consumed += result.frames_read;
                if result.status == StreamingReadStatus::Ended {
                    assert_eq!(consumed, FRAMES);
                    break;
                }
                std::thread::yield_now();
            }
        });
        let mut written = 0;
        let mut round = 0;
        let mut resized = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while written < FRAMES {
            assert!(std::time::Instant::now() < deadline);
            let capacity = [16, 33, 127, 257][round % 4];
            resized += usize::from(producer.try_resize_buffer(capacity).unwrap());
            let end = (written + 17).min(FRAMES);
            written += producer.write_interleaved(&input[written * CHANNELS..end * CHANNELS]);
            round += 1;
            std::thread::yield_now();
        }
        producer.finish();
        reader.join().unwrap();
        assert!(resized > 1);
    });
}
