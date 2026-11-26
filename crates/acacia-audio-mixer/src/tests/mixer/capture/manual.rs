use super::*;

#[test]
fn a_failed_worker_releases_a_waiting_manual_producer() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    clock.set_manual_output(true);
    let (progress, ready) = std::sync::mpsc::sync_channel(1);
    let (mut producer, consumer) = rtrb::RingBuffer::new(2);
    let worker = std::thread::spawn(move || {
        drop(consumer);
        drop(progress);
    });
    let wait = WriterWait::new(clock, worker.thread().clone(), ready);
    let shared = CaptureShared::default();
    assert_eq!(wait.push(&mut producer, &shared, &[0.5; 20], 2), 1);
    worker.join().unwrap();
    assert!(shared.finished.load(Ordering::Acquire));
    assert!(shared.status().error.unwrap().contains("writer stopped"));
}
