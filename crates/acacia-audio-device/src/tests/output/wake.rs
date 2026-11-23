use super::*;
use acacia_audio_mixer::command::VoiceStart;
use std::sync::{atomic::AtomicBool, mpsc};
use std::time::Duration;

#[test]
fn consumed_blocks_wake_producer_without_waiting_for_its_timer() {
    let (mut producer, mut consumer, sender, control) = bridge_with_callback(512, 128);
    play(
        &sender,
        &control,
        vec![0.25; 48_000],
        48_000,
        VoiceStart::default(),
    );
    producer.pump();
    let stopped = Arc::new(AtomicBool::new(false));
    let closing = stopped.clone();
    let wake = producer.wake.clone();
    let (ready, registered) = mpsc::channel();
    let (release, may_wait) = mpsc::channel();
    let (pumped, completed) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        producer.wake.register();
        let mut observed = producer.wake.snapshot();
        ready.send(()).unwrap();
        may_wait.recv().unwrap();
        while !closing.load(Ordering::Acquire) {
            // Model a timer that cannot replenish the queue before the next
            // device burst. Only the consumer's notification should wake us.
            producer.wake.wait(observed, Duration::from_secs(10));
            if closing.load(Ordering::Acquire) {
                break;
            }
            observed = producer.wake.snapshot();
            producer.pump();
            pumped.send(observed).unwrap();
        }
    });
    registered.recv_timeout(Duration::from_secs(2)).unwrap();

    let mut output = [0.0; 128];
    let mut woke = true;
    for burst in 0..8 {
        for _ in 0..4 {
            assert_eq!(
                measure_memory_operations(|| {
                    assert_eq!(consumer.render(&mut output), 0);
                }),
                MemoryOperations {
                    allocations: 0,
                    deallocations: 0,
                    allocated_bytes: 0,
                    deallocated_bytes: 0,
                    peak_live_bytes: 0,
                }
            );
            assert_eq!(output, [0.25; 128]);
        }
        if burst == 0 {
            // The first notification precedes park: it must remain pending.
            release.send(()).unwrap();
        }
        let expected = wake.snapshot();
        let deadline = std::time::Instant::now() + Duration::from_millis(500);
        // A spurious wake or retained unpark token may produce an earlier
        // acknowledgment. Wait for the pump after this burst's notification.
        loop {
            match completed
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            {
                Ok(sequence) if sequence == expected => break,
                Ok(_) => continue,
                Err(_) => {
                    woke = false;
                    break;
                }
            }
        }
        if !woke {
            break;
        }
    }
    stopped.store(true, Ordering::Release);
    wake.notify();
    worker.join().unwrap();
    assert!(woke, "returning a consumed block must wake the producer");
}
