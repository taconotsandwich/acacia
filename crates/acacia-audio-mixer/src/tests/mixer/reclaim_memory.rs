use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn command() -> Reclaim {
    Reclaim::Command(AudioCommand::SetMasterVolume { volume: 0.5 })
}

#[test]
fn reclaim_admission_refuses_before_allocating_and_empty_receivers_need_no_storage() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            reclaim_channel(4, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
        let receiver = ReclaimReceiver::empty();
        let cloned = receiver.clone();
        assert_eq!(drain_reclaims(&receiver), 0);
        assert!(matches!(cloned.try_recv(), Err(rtrb::PopError::Empty)));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn reclaim_storage_follows_both_endpoints_and_receiver_clones() {
    let memory = AudioMemory::default();
    let (mut sender, receiver) = reclaim_channel(2, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained >= (reclaim_capacity(2) * size_of::<Reclaim>()) as u64);
    memory.set_limit(None, retained).unwrap();
    let observer = memory.clone();
    drop(memory);
    let cloned = receiver.clone();
    let operations = measure_memory_operations(|| {
        sender.push(command()).unwrap();
        assert!(matches!(
            cloned.try_recv(),
            Ok(Reclaim::Command(AudioCommand::SetMasterVolume {
                volume: 0.5
            }))
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(sender);
    drop(receiver);
    assert_eq!(observer.usage(None).reserved_bytes, retained);
    drop(cloned);
    assert_eq!(observer.usage(None).reserved_bytes, 0);

    observer.set_limit(None, u64::MAX).unwrap();
    let (sender, receiver) = reclaim_channel(2, &observer).unwrap();
    let retained = observer.usage(None).reserved_bytes;
    drop(receiver);
    assert!(sender.is_abandoned());
    let shared = observer.usage(None).reserved_bytes;
    assert!(shared > 0 && shared < retained);
    drop(sender);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn pending_reclaim_admission_rolls_back_without_releasing_the_retained_receiver() {
    let memory = AudioMemory::default();
    let (sender, receiver) = reclaim_channel(1, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let diagnostics = AudioDiagnostics::default();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            Reclaimer::new(sender, 1, diagnostics.clone(), &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(drain_reclaims(&receiver), 0);
    drop(receiver);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn disconnected_reclaimer_retains_budget_and_applies_bounded_callback_backpressure() {
    let memory = AudioMemory::default();
    let (sender, receiver) = reclaim_channel(1, &memory).unwrap();
    let diagnostics = AudioDiagnostics::default();
    let mut reclaimer = Reclaimer::new(sender, 1, diagnostics, &memory).unwrap();
    drop(receiver);
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let mut accepted = 0;
    let operations = measure_memory_operations(|| {
        for _ in 0..reclaim_capacity(1) {
            if !reclaimer.prepare_command() {
                break;
            }
            reclaimer.defer(command());
            accepted += 1;
        }
        reclaimer.retry_pending();
    });
    assert!(accepted > 0 && accepted < reclaim_capacity(1));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(reclaimer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
