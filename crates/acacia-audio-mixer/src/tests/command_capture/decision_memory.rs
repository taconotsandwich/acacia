use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_audio_core::{AudioError, AudioMemory};

#[test]
fn replay_decision_storage_follows_the_last_trace_owner() {
    let memory = AudioMemory::default();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut failure = None;
    let allocations = measure_memory_operations(|| {
        failure = Some(ReplayFailure::new(&memory).unwrap());
    });
    let failure = failure.unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes,
        allocations.allocated_bytes - allocations.deallocated_bytes
    );
    let decision = RecordedDecision {
        queries: 2,
        first_true: Some(1),
        reversed: false,
    };
    let first = DecisionTrace::replay(decision, Arc::clone(&failure)).unwrap();
    let second = DecisionTrace::replay(decision, Arc::clone(&failure)).unwrap();
    drop(failure);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let operations = measure_memory_operations(|| {
        assert!(!first.query(|| panic!("replay cannot inspect a live producer")));
        assert!(first.query(|| panic!("replay cannot inspect a live producer")));
        assert!(!first.query(|| true));
        assert!(
            second
                .replay
                .as_ref()
                .unwrap()
                .failed
                .value
                .load(Ordering::Relaxed)
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(first);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(second);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_decision_budget_failure_allocates_nothing_and_can_retry() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            ReplayFailure::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let failure = ReplayFailure::new(&memory).unwrap();
    assert!(
        DecisionTrace::replay(
            RecordedDecision {
                queries: 1,
                first_true: Some(1),
                reversed: false,
            },
            failure
        )
        .is_err()
    );
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
