use super::*;

fn clip() -> crate::AudioClip {
    crate::AudioClip::buffered(vec![0.25; 16].into(), 48_000, 1, 16, 16.0 / 48_000.0)
}

#[test]
fn sample_payloads_and_other_categories_compete_for_the_same_total() {
    let banks = crate::AudioBanks::default();
    let memory = banks.memory();
    let samples = clip();
    banks.admit([&samples]).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(
        retained > 64,
        "sample registry storage is charged separately from its payload"
    );
    memory.set_limit(None, retained + 16).unwrap();
    let stream = memory.reserve(AudioMemoryCategory::Streams, 16).unwrap();
    assert!(matches!(
        memory.reserve(AudioMemoryCategory::Analysis, 1),
        Err(AudioError::MemoryBudget {
            category: None,
            available: 0,
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained + 16);
    drop(banks);
    assert_eq!(memory.samples().pcm_bytes, 64);
    drop(samples);
    let analysis = memory
        .reserve(AudioMemoryCategory::Analysis, retained)
        .unwrap();
    assert_eq!(memory.samples().pcm_bytes, 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained + 16);
    drop((stream, analysis));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn copied_decode_headroom_transfers_to_pcm_and_failed_builds_release_it() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), 100)
        .unwrap();
    let copy = memory.reserve(AudioMemoryCategory::Samples, 20).unwrap();
    let result = memory.allocate_clip(100, Some(copy), || {
        Err(AudioError::Decode("fixture failed".into()))
    });
    assert!(matches!(result, Err(AudioError::Decode(_))));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let copy = memory.reserve(AudioMemoryCategory::Samples, 20).unwrap();
    let samples = memory
        .allocate_clip(100, Some(copy), || Ok(clip()))
        .unwrap();
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Samples))
            .reserved_bytes,
        64
    );
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Samples)).peak_bytes,
        100
    );
    drop(samples);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn total_and_category_limits_reject_without_consuming_headroom() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 100).unwrap();
    budget
        .set_limit(Some(AudioMemoryCategory::Streams), 60)
        .unwrap();
    let streams = budget.reserve(AudioMemoryCategory::Streams, 60).unwrap();
    assert!(matches!(
        budget.reserve(AudioMemoryCategory::Streams, 1),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Streams),
            available: 0,
            ..
        })
    ));
    assert!(matches!(
        budget.reserve(AudioMemoryCategory::Samples, 41),
        Err(AudioError::MemoryBudget {
            category: None,
            available: 40,
            ..
        })
    ));
    assert_eq!(budget.usage(None).reserved_bytes, 60);
    assert_eq!(budget.usage(None).rejected_allocations, 2);
    assert_eq!(
        budget
            .usage(Some(AudioMemoryCategory::Streams))
            .rejected_allocations,
        1
    );
    let samples = budget.reserve(AudioMemoryCategory::Samples, 40).unwrap();
    assert_eq!(budget.usage(None).peak_bytes, 100);
    drop(streams);
    assert_eq!(budget.usage(None).reserved_bytes, 40);
    drop(samples);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
    assert_eq!(budget.usage(None).peak_bytes, 100);
}

#[test]
fn replacing_live_allocations_requires_overlap_headroom() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 128).unwrap();
    let old = budget.reserve(AudioMemoryCategory::Streams, 80).unwrap();
    assert!(budget.reserve(AudioMemoryCategory::Streams, 80).is_err());
    assert_eq!(budget.usage(None).reserved_bytes, 80);
    budget.set_limit(None, 160).unwrap();
    let replacement = budget.reserve(AudioMemoryCategory::Streams, 80).unwrap();
    drop(old);
    assert_eq!(budget.usage(None).reserved_bytes, 80);
    assert_eq!(budget.usage(None).peak_bytes, 160);
    drop(replacement);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn decode_reservations_transfer_to_allocations_without_double_counting() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 100).unwrap();
    let mut temporary = budget.reserve(AudioMemoryCategory::Samples, 100).unwrap();
    let pcm = temporary.split(60);
    let encoded = temporary.split(10);
    drop(temporary);
    assert_eq!(budget.usage(None).reserved_bytes, 70);
    assert_eq!(budget.usage(None).peak_bytes, 100);
    drop(pcm);
    assert_eq!(budget.usage(None).reserved_bytes, 10);
    drop(encoded);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn growing_decode_headroom_preserves_the_original_reservation_on_failure() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 100).unwrap();
    let mut encoded = budget.reserve(AudioMemoryCategory::Samples, 40).unwrap();
    assert!(encoded.grow_to(101).is_err());
    assert_eq!(budget.usage(None).reserved_bytes, 40);
    encoded.grow_to(100).unwrap();
    assert_eq!(budget.usage(None).reserved_bytes, 100);
    let pcm = encoded.split(60);
    drop(encoded);
    assert_eq!(budget.usage(None).reserved_bytes, 60);
    drop(pcm);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn requests_cannot_wrap_counters_at_the_unlimited_boundary() {
    let budget = MemoryBudget::default();
    let reserved = budget
        .reserve(AudioMemoryCategory::Samples, u64::MAX)
        .unwrap();
    assert!(budget.reserve(AudioMemoryCategory::Samples, 1).is_err());
    assert!(budget.reserve(AudioMemoryCategory::Streams, 1).is_err());
    assert_eq!(budget.usage(None).reserved_bytes, u64::MAX);
    drop(reserved);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn limits_cannot_disown_live_allocations() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 100).unwrap();
    let allocation = budget.reserve(AudioMemoryCategory::Samples, 80).unwrap();
    assert!(budget.set_limit(None, 79).is_err());
    assert_eq!(budget.usage(None).limit_bytes, 100);
    assert_eq!(budget.usage(None).rejected_allocations, 0);
    drop(allocation);
    budget.set_limit(None, 0).unwrap();
    assert!(budget.reserve(AudioMemoryCategory::Samples, 1).is_err());
}

#[test]
fn release_does_not_take_the_admission_lock() {
    let budget = MemoryBudget::default();
    let allocation = budget.reserve(AudioMemoryCategory::Dsp, 64).unwrap();
    let guard = budget.0.limits.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        drop(allocation);
        tx.send(()).unwrap();
    });
    let released = rx.recv_timeout(std::time::Duration::from_secs(2));
    drop(guard);
    worker.join().unwrap();
    released.unwrap();
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn concurrent_admission_never_exceeds_the_shared_limit() {
    let budget = MemoryBudget::default();
    budget.set_limit(None, 16).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(33));
    let (tx, rx) = std::sync::mpsc::channel();
    let workers: Vec<_> = (0..32)
        .map(|index| {
            let budget = budget.clone();
            let barrier = barrier.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let category = if index % 2 == 0 {
                    AudioMemoryCategory::Samples
                } else {
                    AudioMemoryCategory::Streams
                };
                let allocation = budget.reserve(category, 1);
                tx.send(allocation.is_ok()).unwrap();
                barrier.wait();
                drop(allocation);
            })
        })
        .collect();
    let successes = (0..32).filter(|_| rx.recv().unwrap()).count();
    let usage = budget.usage(None);
    barrier.wait();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(successes, 16);
    assert_eq!(usage.reserved_bytes, 16);
    assert_eq!(usage.peak_bytes, 16);
    assert_eq!(budget.usage(None).reserved_bytes, 0);
}

#[test]
fn bank_decoding_does_not_block_admission_in_other_categories() {
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let memory = AudioMemory::default();
    let held = clip();
    memory.admit([&held]).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let record = baseline - held.sample_bytes();
    memory.set_limit(None, baseline + 164 + record).unwrap();
    let (entered_tx, entered_rx) = channel();
    let (resume_tx, resume_rx) = channel();
    let decoding = memory.clone();
    let decoder = std::thread::spawn(move || {
        decoding.allocate_clip(100, None, || {
            entered_tx.send(()).unwrap();
            resume_rx.recv().unwrap();
            Ok(clip())
        })
    });
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let other = memory.clone();
    let (admitted_tx, admitted_rx) = channel();
    let worker = std::thread::spawn(move || {
        let reserved = other.reserve(AudioMemoryCategory::Streams, 64);
        let _ = admitted_tx.send(reserved);
    });
    let admitted = admitted_rx.recv_timeout(Duration::from_secs(2));
    // Always unblock the decoder before asserting, including the negative control.
    resume_tx.send(()).unwrap();
    let samples = decoder.join().unwrap().unwrap();
    worker.join().unwrap();
    let stream = admitted
        .expect("stream admission must not wait for bank decoding")
        .unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline + 128 + record);
    assert_eq!(memory.usage(None).peak_bytes, baseline + 164 + record);
    drop((stream, samples, held));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
