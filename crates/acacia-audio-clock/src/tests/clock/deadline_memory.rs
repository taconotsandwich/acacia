use super::*;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn record(id: u64) -> RecordedDeadline {
    RecordedDeadline {
        id,
        beat: id as f64,
        sample: id * 500,
        triggered: false,
    }
}

fn time(record: RecordedDeadline) -> RecordedScheduledTime {
    RecordedScheduledTime::Musical {
        deadline: record,
        offset_frames: 0,
    }
}

#[test]
fn replay_deadline_owners_retain_exact_storage_and_release_after_registry_drop() {
    let memory = AudioMemory::default();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut schedule = ReplaySchedule::new(Arc::new(DspClock::new(1_000)), &memory);
    let mut held = None;
    let operations = measure_memory_operations(|| {
        held = Some(schedule.time(time(record(1))).unwrap());
    });
    assert_eq!(
        memory.usage(None).reserved_bytes,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let held = held.unwrap();
    let retained = held.clone();
    let operations = measure_memory_operations(|| {
        assert_eq!(schedule.time(time(record(1))).unwrap(), held);
    });
    assert_eq!(operations, MemoryOperations::default());
    drop(schedule);
    assert_eq!(
        memory.usage(None).reserved_bytes,
        arc_storage_bytes::<Deadline>() as u64
    );
    drop(held);
    assert_eq!(retained.deadline_sample(), 500);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_deadline_refuses_before_allocation_and_failed_updates_roll_back() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let mut schedule = ReplaySchedule::new(Arc::new(DspClock::new(1_000)), &memory);
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            schedule.time(time(record(1))),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(schedule.points.is_empty());
    memory.set_limit(None, u64::MAX).unwrap();
    let held = schedule.time(time(record(1))).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory
        .set_limit(None, baseline + arc_storage_bytes::<Deadline>() as u64 + 16)
        .unwrap();
    let updates = || {
        vec![
            RecordedDeadlineUpdate {
                deadline: record(2),
                sample: 2_000,
            },
            RecordedDeadlineUpdate {
                deadline: record(3),
                sample: 3_000,
            },
        ]
    };
    assert!(matches!(
        schedule.update(updates()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(schedule.points.len(), 1);
    assert_eq!(held.deadline_sample(), 500);
    memory.set_limit(None, u64::MAX).unwrap();
    let update = schedule.update(updates()).unwrap();
    let second = schedule.time(time(record(2))).unwrap();
    let third = schedule.time(time(record(3))).unwrap();
    let operations = measure_memory_operations(|| update.apply());
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!((second.deadline_sample(), third.deadline_sample()), (2_000, 3_000));
    drop((schedule, update, held, second, third));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn invalid_replayed_batch_preserves_existing_deadlines_and_admission() {
    let memory = AudioMemory::default();
    let mut schedule = ReplaySchedule::new(Arc::new(DspClock::new(1_000)), &memory);
    let held = schedule.time(time(record(1))).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let mut changed = record(1);
    changed.beat = 2.0;
    assert!(
        schedule
            .update(vec![
                RecordedDeadlineUpdate {
                    deadline: record(2),
                    sample: 2_000
                },
                RecordedDeadlineUpdate {
                    deadline: changed,
                    sample: 3_000
                },
            ])
            .is_err()
    );
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(schedule.points.len(), 1);
    assert_eq!(held.deadline_sample(), 500);
    let updates = schedule
        .update(vec![
            RecordedDeadlineUpdate {
                deadline: record(1),
                sample: 2_000,
            },
            RecordedDeadlineUpdate {
                deadline: record(1),
                sample: 3_000,
            },
        ])
        .unwrap();
    updates.apply();
    assert_eq!(held.deadline_sample(), 3_000);
    assert_eq!(schedule.points.len(), 1);
}
