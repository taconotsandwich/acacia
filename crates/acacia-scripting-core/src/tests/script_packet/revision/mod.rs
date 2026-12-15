use super::*;

#[test]
fn counter_starts_at_one_and_never_reuses_burned_values() {
    let mut counter = RevisionCounter::new();
    assert_eq!(counter.next_revision().unwrap(), Revision::FIRST);

    let burned = counter.burn(3).unwrap();
    assert_eq!(burned.first().value(), 2);
    assert_eq!(burned.last().value(), 4);
    assert_eq!(burned.len(), 3);
    assert_eq!(counter.next_revision().unwrap().value(), 5);
}

#[test]
fn failed_reservation_does_not_wrap_or_change_the_counter() {
    let current = Revision::new(u64::MAX - 1).unwrap();
    let mut counter = RevisionCounter::with_current(current);

    assert_eq!(counter.reserve(2), Err(RevisionExhausted));
    assert_eq!(counter.current(), Some(current));
    assert_eq!(counter.next_revision().unwrap().value(), u64::MAX);
    assert_eq!(counter.next_revision(), Err(RevisionExhausted));
}

#[test]
fn zero_is_not_a_wire_revision() {
    assert_eq!(Revision::try_from(0), Err(ZeroRevision));
    assert_eq!(Revision::try_from(1).unwrap(), Revision::FIRST);
}

#[test]
fn storage_epochs_are_monotonic_across_sequential_and_interleaved_worlds() {
    let authority = StorageEpochAuthority::new();
    let mut first = ScriptStorageEpoch::default_in(&authority);
    let mut second = ScriptStorageEpoch::default_in(&authority);
    assert!(second.get() > first.get());

    let second_dispatch = second.claim_for_dispatch_in(&authority).unwrap();
    assert_eq!(second_dispatch, second.revision());
    let first_dispatch = first.claim_for_dispatch_in(&authority).unwrap();
    assert!(first_dispatch > second_dispatch);
    let second_again = second.claim_for_dispatch_in(&authority).unwrap();
    assert!(second_again > first_dispatch);
    assert_eq!(second.claim_for_dispatch_in(&authority).unwrap(), second_again);

    let mut global_first = ScriptStorageEpoch::default();
    let mut global_second = ScriptStorageEpoch::default();
    assert!(global_second.get() > global_first.get());

    let global_second_dispatch = global_second.claim_for_dispatch().unwrap();
    let global_first_dispatch = global_first.claim_for_dispatch().unwrap();
    assert!(global_first_dispatch > global_second_dispatch);
    let global_second_again = global_second.claim_for_dispatch().unwrap();
    assert!(global_second_again > global_first_dispatch);
    assert!(global_second.claim_for_dispatch().unwrap() >= global_second_again);
}

#[test]
fn an_epoch_built_from_another_owners_revision_claims_a_newer_one_for_dispatch() {
    let mut first = ScriptStorageEpoch::new(Revision::FIRST);
    let claimed = first.advance().unwrap();
    let mut second = ScriptStorageEpoch::new(claimed);

    assert!(second.claim_for_dispatch().unwrap() > claimed);
}

#[test]
fn concurrent_world_epoch_claims_are_process_unique() {
    let mut epochs = (0..8)
        .map(|_| std::thread::spawn(|| ScriptStorageEpoch::default().get()))
        .map(|thread| thread.join().unwrap())
        .collect::<Vec<_>>();
    epochs.sort_unstable();
    epochs.dedup();
    assert_eq!(epochs.len(), 8);
}

#[test]
fn world_snapshots_do_not_clone_storage_epoch_claimants() {
    let mut source = acacia_ecs::World::new();
    source.insert_resource(ScriptStorageEpoch::default());
    let source_epoch = source.resource::<ScriptStorageEpoch>().get();
    let mut snapshot = source.snapshot();
    assert!(snapshot.get_resource::<ScriptStorageEpoch>().is_none());
    snapshot.insert_resource(ScriptStorageEpoch::default());
    assert!(snapshot.resource::<ScriptStorageEpoch>().get() > source_epoch);
}
