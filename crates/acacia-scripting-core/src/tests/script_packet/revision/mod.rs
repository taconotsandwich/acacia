use super::*;
use crate::field_map::DynamicFieldKind;

fn fixed(name: &str, ecs_offset: u16, type_tag: u8) -> FieldEntry {
    FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag,
        ecs_offset,
        name: name.to_owned(),
    }
}

fn dynamic(name: &str) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: 13,
        name: name.to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

#[test]
fn counter_starts_at_one_and_never_reuses_burned_values() {
    let mut counter = RevisionCounter::new();
    assert_eq!(counter.next_revision().unwrap(), Revision::FIRST);

    let burned = counter.burn(3).unwrap();
    assert_eq!(burned.first().get(), 2);
    assert_eq!(burned.last().get(), 4);
    assert_eq!(burned.len(), 3);
    assert_eq!(counter.next_revision().unwrap().get(), 5);
}

#[test]
fn failed_reservation_does_not_wrap_or_change_the_counter() {
    let current = Revision::new(u64::MAX - 1).unwrap();
    let mut counter = RevisionCounter::with_current(current);

    assert_eq!(counter.reserve(2), Err(RevisionExhausted));
    assert_eq!(counter.current(), Some(current));
    assert_eq!(counter.next_revision().unwrap().get(), u64::MAX);
    assert_eq!(counter.next_revision(), Err(RevisionExhausted));
}

#[test]
fn zero_is_not_a_wire_revision() {
    assert_eq!(Revision::try_from(0), Err(ZeroRevision));
    assert_eq!(Revision::try_from(1).unwrap(), Revision::FIRST);
}

#[test]
fn storage_epochs_are_monotonic_across_sequential_and_interleaved_worlds() {
    let mut first = ScriptStorageEpoch::default();
    let mut second = ScriptStorageEpoch::default();
    assert!(second.get() > first.get());

    let second_dispatch = second.claim_for_dispatch().unwrap();
    let first_dispatch = first.claim_for_dispatch().unwrap();
    assert!(first_dispatch > second_dispatch);
    let second_again = second.claim_for_dispatch().unwrap();
    assert!(second_again > first_dispatch);
    assert_eq!(second.claim_for_dispatch().unwrap(), second_again);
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

#[test]
fn field_ids_follow_fixed_layout_then_utf16_ordinal_dynamic_names() {
    let supplementary = "\u{10000}";
    let private_use = "\u{e000}";
    let fixed_fields = vec![
        fixed("laterOffset", 8, 1),
        fixed(private_use, 4, 2),
        fixed(supplementary, 4, 2),
    ];
    let dynamic_fields = vec![dynamic("zeta"), dynamic("alpha")];

    let ids = DeterministicFieldIds::new(&fixed_fields, &dynamic_fields).unwrap();
    let names = ids
        .assignments()
        .iter()
        .map(|assignment| assignment.canonical_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        vec![supplementary, private_use, "laterOffset", "alpha", "zeta"]
    );
    assert_eq!(ids.id_for_name("missing"), None);
}

#[test]
fn field_id_assignment_rejects_duplicate_names() {
    let duplicate = DeterministicFieldIds::new(&[fixed("same", 0, 1)], &[dynamic("same")]);
    assert!(matches!(
        duplicate,
        Err(FieldIdError::DuplicateCanonicalName { .. })
    ));
}
