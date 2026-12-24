    use super::*;

    #[derive(Default)]
    struct StorageMutationObservation {
        calls: usize,
        epoch: Option<Revision>,
        journal_was_empty: bool,
        mutations: Vec<ScriptStorageMutation>,
    }

    impl Resource for StorageMutationObservation {}

    fn observe_storage_mutations(world: &mut World, mutations: &[ScriptStorageMutation]) {
        let epoch = world.resource::<ScriptStorageEpoch>().revision();
        let journal_was_empty = world.resource::<ScriptMutationJournal>().is_empty();
        let mut observation = world.resource_mut::<StorageMutationObservation>();
        observation.calls += 1;
        observation.epoch = Some(epoch);
        observation.journal_was_empty = journal_was_empty;
        observation.mutations.extend_from_slice(mutations);
    }

    fn script(entity_bits: u64, type_id: u64) -> OwnerKey {
        OwnerKey::script(entity_bits, type_id, type_id + 100, type_id + 200).unwrap()
    }

    #[test]
    fn repeated_fields_coalesce_and_drain_resets_the_journal() {
        let owner = script(1, 10);
        let mut journal = ScriptMutationJournal::with_capacity(4);

        assert_eq!(
            journal.record_field(owner, 2),
            ScriptMutationRecordOutcome::Recorded
        );
        assert_eq!(
            journal.record_field(owner, 2),
            ScriptMutationRecordOutcome::Coalesced
        );
        assert_eq!(journal.read().fields.len(), 1);

        let drained = journal.drain();
        assert_eq!(
            drained.fields,
            vec![ScriptFieldMutation { owner, field_id: 2 }]
        );
        assert!(journal.is_empty());
    }

    #[test]
    fn script_type_keeps_same_entity_field_mutations_isolated() {
        let first = script(7, 10);
        let second = script(7, 11);
        let mut journal = ScriptMutationJournal::with_capacity(4);

        journal.record_field(first, 3);
        journal.record_field(second, 3);

        let batch = journal.read();
        assert_eq!(batch.fields.len(), 2);
        assert!(batch.fields.contains(&ScriptFieldMutation {
            owner: first,
            field_id: 3,
        }));
        assert!(batch.fields.contains(&ScriptFieldMutation {
            owner: second,
            field_id: 3,
        }));
    }

    #[test]
    fn owner_resync_supersedes_fields_without_cross_owner_loss() {
        let first = script(1, 10);
        let second = script(1, 11);
        let mut journal = ScriptMutationJournal::with_capacity(4);
        journal.record_field(first, 2);
        journal.record_field(first, 3);
        journal.record_field(second, 2);

        assert_eq!(
            journal.record_owner_resync(first),
            ScriptMutationRecordOutcome::Recorded
        );
        assert_eq!(
            journal.record_field(first, 4),
            ScriptMutationRecordOutcome::Coalesced
        );

        let batch = journal.read();
        assert_eq!(batch.owner_resyncs, vec![first]);
        assert_eq!(
            batch.fields,
            vec![ScriptFieldMutation {
                owner: second,
                field_id: 2,
            }]
        );
    }

    #[test]
    fn bounded_overflow_forces_an_explicit_full_resync() {
        let mut journal = ScriptMutationJournal::with_capacity(2);
        journal.record_field(script(1, 10), 1);
        journal.record_field(script(1, 10), 2);

        assert_eq!(
            journal.record_field(script(2, 10), 1),
            ScriptMutationRecordOutcome::FullResyncRequired
        );
        let batch = journal.read();
        assert!(batch.full_resync_required);
        assert!(batch.owner_resyncs.is_empty());
        assert!(batch.fields.is_empty());
    }

    #[test]
    fn empty_storage_publication_is_a_resource_and_observer_no_op() {
        let mut world = World::new();
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));

        assert_eq!(publish_script_storage_mutations(&mut world, &[]), Ok(None));
        assert!(world.get_resource::<ScriptStorageEpoch>().is_none());
        assert!(world.get_resource::<ScriptMutationJournal>().is_none());
        assert_eq!(world.resource::<StorageMutationObservation>().calls, 0);
    }

    #[test]
    fn two_phase_storage_publication_orders_epoch_observer_and_journal() {
        let mut world = World::new();
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));
        let previous_epoch = world.resource::<ScriptStorageEpoch>().revision();
        let mutations = [
            ScriptStorageMutation::updated(script(7, 10)),
            ScriptStorageMutation::removed(script(8, 11)),
        ];

        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let publication_revision = publication.revision();
        assert_ne!(publication_revision, previous_epoch);
        assert_eq!(
            world.resource::<ScriptStorageEpoch>().revision(),
            publication_revision
        );
        assert!(world.resource::<ScriptMutationJournal>().is_empty());

        publication.invalidate(&mut world, &mutations);
        let observation = world.resource::<StorageMutationObservation>();
        assert_eq!(observation.calls, 1);
        assert_eq!(observation.epoch, Some(publication_revision));
        assert!(observation.journal_was_empty);
        assert_eq!(observation.mutations, mutations);
        drop(observation);

        assert_eq!(
            publication.finish(&mut world, &mutations),
            publication_revision
        );
        assert_eq!(
            world.resource::<ScriptStorageEpoch>().revision(),
            publication_revision
        );
        let batch = world.resource::<ScriptMutationJournal>().read();
        assert_eq!(batch.owner_resyncs, vec![script(7, 10), script(8, 11)]);
    }

    #[test]
    fn one_shot_storage_publication_composes_the_two_phase_contract() {
        let mut world = World::new();
        world.insert_resource(StorageMutationObservation::default());
        world.insert_resource(ScriptStorageMutationObserver::new(
            observe_storage_mutations,
        ));
        let mutation = ScriptStorageMutation::removed(script(9, 12));

        let revision = publish_script_storage_mutations(&mut world, &[mutation])
            .unwrap()
            .unwrap();

        assert_eq!(world.resource::<ScriptStorageEpoch>().revision(), revision);
        assert_eq!(world.resource::<StorageMutationObservation>().calls, 1);
        assert_eq!(
            world
                .resource::<ScriptMutationJournal>()
                .read()
                .owner_resyncs,
            vec![mutation.owner()]
        );
    }

    #[test]
    fn nested_native_epoch_publication_joins_the_active_world_revision() {
        let mut world = World::new();
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let revision = publication.revision();

        assert_eq!(
            advance_or_join_script_storage_mutation_publication(&mut world).unwrap(),
            revision
        );
        assert_eq!(world.resource::<ScriptStorageEpoch>().revision(), revision);

        publication.finish(&mut world, &[]);
        let next = advance_or_join_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(next, revision);
    }

    #[test]
    fn nested_packet_mutation_advances_the_active_publication_revision() {
        let mut world = World::new();
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let initial = publication.revision();

        let advanced = advance_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(advanced, initial);
        assert_eq!(publication.revision(), advanced);
        assert_eq!(
            advance_or_join_script_storage_mutation_publication(&mut world).unwrap(),
            advanced
        );
        assert_eq!(publication.finish(&mut world, &[]), advanced);
    }

    #[test]
    fn active_publication_refreshes_after_another_world_claim_before_dispatch() {
        let mut first = World::new();
        let publication = begin_script_storage_mutation_publication(&mut first, true)
            .unwrap()
            .unwrap();
        let first_revision = publication.revision();
        let second_revision = ScriptStorageEpoch::default().revision();
        assert!(second_revision > first_revision);

        let refreshed = claim_script_storage_epoch_for_dispatch(&mut first).unwrap();
        assert!(refreshed > second_revision);
        assert_eq!(publication.revision(), refreshed);
        assert_eq!(publication.finish(&mut first, &[]), refreshed);
    }

    #[test]
    fn dropped_publication_clears_the_active_world_after_unwind() {
        let mut world = World::new();
        let mut abandoned_revision = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let publication = begin_script_storage_mutation_publication(&mut world, true)
                .unwrap()
                .unwrap();
            abandoned_revision = Some(publication.revision());
            panic!("abort storage publication");
        }));
        assert!(result.is_err());

        let next = advance_or_join_script_storage_mutation_publication(&mut world).unwrap();
        assert_ne!(Some(next), abandoned_revision);
    }
