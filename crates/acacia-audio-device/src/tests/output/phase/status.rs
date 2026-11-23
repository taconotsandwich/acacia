use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn phase_status_admits_its_boxed_failure_callback_before_allocating() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            Status::new(
                move || {
                    observed.fetch_add(1, Ordering::Relaxed);
                },
                &memory
            ),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(Arc::strong_count(&calls), 1);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn phase_notification_refusal_releases_partial_storage_and_allows_retry() {
    let memory = AudioMemory::default();
    let status = Status::new(|| {}, &memory).unwrap();
    let status_bytes = memory.usage(None).reserved_bytes;
    let notifications = Notifications::new(&status, &memory).unwrap();
    let total = memory.usage(None).reserved_bytes;
    drop(notifications);
    assert_eq!(memory.usage(None).reserved_bytes, status_bytes);
    memory.set_limit(None, total - 1).unwrap();
    assert!(matches!(
        Notifications::new(&status, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, status_bytes);
    assert_eq!(Arc::strong_count(&status), 1);
    assert_eq!(status.prepared.load(Ordering::Relaxed), -1);
    assert_eq!(status.failed.load(Ordering::Relaxed), 0);
    memory.set_limit(None, total).unwrap();
    let notifications = Notifications::new(&status, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, total);
    drop(status);
    drop(notifications);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn framework_notifications_retain_storage_and_ignore_retired_output() {
    let memory = AudioMemory::default();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let status = Status::new(
        move || {
            observed.fetch_add(1, Ordering::Relaxed);
        },
        &memory,
    )
    .unwrap();
    let notifications = Notifications::new(&status, &memory).unwrap();
    let prepared = notifications.prepared.clone();
    let completed = notifications.completed.clone();
    let bytes = memory.usage(None).reserved_bytes;
    drop(notifications);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        prepared.call((1,));
        assert_eq!(status.prepared.load(Ordering::Acquire), 1);
        completed.call((0,));
        completed.call((0,));
        assert_eq!(status.failed.load(Ordering::Acquire), 2);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    status.live.store(false, Ordering::Release);
    status.failed.store(0, Ordering::Release);
    drop(status);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    prepared.call((0,));
    completed.call((0,));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    drop(prepared);
    assert!(memory.usage(None).reserved_bytes < bytes);
    drop(completed);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(Arc::strong_count(&calls), 1);
}
