use super::*;

#[test]
fn snapshot_materializes_managed_placeholder_storage() {
    let mut fixture = Fixture::new();
    let initial_storage_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let batch = fixture.snapshot_batch(1);
    let ack = fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    assert_eq!(ack.sequence(), NonZeroU64::MIN);

    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    {
        let store = fixture.world.resource::<ManagedScriptStore>();
        let entry = store.get(entity, ScriptTypeId(SCRIPT_TYPE_ID)).unwrap();
        assert_eq!(entry.slot().gc_handle, 0);
        assert_eq!(entry.fixed_fields(), 120_i32.to_le_bytes());
    }
    assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > initial_storage_epoch);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .unwrap()
            .get(SCRIPT_TYPE_ID, "Name")
            .unwrap()
            .bytes,
        string_payload("Acacia")
    );
    assert_eq!(
        fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap()
            .origin("Game.Player"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
}

#[test]
fn snapshot_update_preserves_live_attachment_and_publishes_owner_resync() {
    let mut fixture = Fixture::new();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let initial = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let live_slot = ScriptSlot::new(
        GCHandle(0xcafe),
        super::entity_bits(entity),
        CallbackMask::NONE,
    );
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(entity, ScriptTypeId(SCRIPT_TYPE_ID), live_slot, 4)
        .unwrap();
    let attachment_identity = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap()
        .attachment_identity();
    let packet_layout_id = fixture
        .world
        .resource::<FieldMapResource>()
        .script_packet_layout_id(SCRIPT_TYPE_ID)
        .unwrap();
    let expected_owner = OwnerKey::script(
        entity_bits(entity),
        SCRIPT_TYPE_ID,
        packet_layout_id,
        attachment_identity,
    )
    .unwrap();
    let first_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert_ne!(first_epoch, initial_epoch);

    fixture
        .world
        .resource_mut::<ScriptMutationJournal>()
        .clear();
    let no_storage_change = EcsIrSnapshotBatch::new(
        NonZeroU64::new(2).unwrap(),
        Default::default(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &no_storage_change,
        )
        .unwrap();
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        first_epoch
    );
    assert!(fixture.world.resource::<ScriptMutationJournal>().is_empty());

    let update = fixture.snapshot_batch_with_health(3, 121, false);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
        .unwrap();

    {
        let store = fixture.world.resource::<ManagedScriptStore>();
        let entry = store.get(entity, ScriptTypeId(SCRIPT_TYPE_ID)).unwrap();
        assert_eq!(entry.slot().gc_handle, 0xcafe);
        assert_eq!(entry.attachment_identity(), attachment_identity);
        assert_eq!(entry.fixed_fields(), 121_i32.to_le_bytes());
    }
    assert_ne!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        first_epoch
    );
    assert_eq!(
        fixture
            .world
            .resource::<ScriptMutationJournal>()
            .read()
            .owner_resyncs,
        vec![expected_owner]
    );
}

#[test]
fn component_hooks_flush_after_mapping_and_storage_publication() {
    let mut fixture = Fixture::new();
    let peer = fixture.peer;
    let network_id = fixture.network_id;
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let observed = Arc::new(AtomicBool::new(false));
    let hook_observed = Arc::clone(&observed);
    fixture.world.on_add(
        ComponentTypeId::of::<PendingScriptFields>(),
        ComponentHook {
            label: "ecs_ir_storage_publication",
            callback: Arc::new(move |world, entity| {
                assert_eq!(
                    world
                        .resource::<NetworkEntityMappings>()
                        .resolve(peer, network_id),
                    Some(entity)
                );
                assert_ne!(world.resource::<ScriptStorageEpoch>().get(), initial_epoch);
                hook_observed.store(true, Ordering::SeqCst);
            }),
        },
    );

    let batch = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    assert!(observed.load(Ordering::SeqCst));
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn malformed_snapshot_is_atomic_and_peer_cleanup_despawns_replica() {
    let mut fixture = Fixture::new();
    let malformed = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![fixture.network_id],
        Vec::new(),
        Vec::new(),
        vec![b"bad".to_vec()],
    )
    .unwrap();
    assert!(
        fixture
            .client
            .apply_snapshot(
                &mut fixture.world,
                fixture.peer,
                &fixture.catalog,
                &malformed,
            )
            .is_err()
    );
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
    assert_eq!(fixture.client.last_applied(fixture.peer), None);

    let valid = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &valid)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    assert_eq!(
        fixture
            .client
            .clear_peer(&mut fixture.world, fixture.peer)
            .unwrap(),
        1
    );
    assert!(!fixture.world.is_alive(entity));
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
}

#[test]
fn script_removal_clears_native_storage_and_pending_attach_intent() {
    let mut fixture = Fixture::new();
    let initial = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let removal = EcsIrSnapshotBatch::new(
        NonZeroU64::new(2).unwrap(),
        Default::default(),
        Vec::new(),
        Vec::new(),
        vec![EcsIrScriptKey::new(fixture.network_id, SCRIPT_TYPE_ID).unwrap()],
        Vec::new(),
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal)
        .unwrap();
    assert!(!has_managed_script(&fixture.world, entity, SCRIPT_TYPE_ID));
    assert!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .is_none()
    );
    assert!(
        fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .is_none()
    );
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal,),
        Err(EcsIrClientApplyError::SequenceReplay { .. })
    ));
}

#[test]
fn postcommit_epoch_supersedes_teardown_cache_before_the_next_managed_crossing() {
    fn encoded_snapshot(
        catalog: &ScriptReplicationCatalog,
        network_id: NetworkEntityId,
        health: i32,
    ) -> Vec<u8> {
        let schema = catalog.record(SCRIPT_TYPE_ID).unwrap();
        let fields = schema
            .fields()
            .iter()
            .map(|field| {
                let bytes = match field.storage() {
                    ScriptFieldStorage::Fixed => health.to_le_bytes().to_vec(),
                    ScriptFieldStorage::Dynamic => string_payload("Acacia"),
                };
                ScriptFieldRecord::try_new(
                    field.field_id().get(),
                    field.storage(),
                    field.policy(),
                    bytes,
                )
                .unwrap()
            })
            .collect();
        let snapshot = ScriptSnapshot::try_new(
            network_id,
            SCRIPT_TYPE_ID,
            schema.layout_id().get(),
            schema.network_schema_id().get(),
            fields,
            None,
        )
        .unwrap();
        let batch = EcsIrSnapshotBatch::new(
            NonZeroU64::MIN,
            Default::default(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![encode_script_snapshot(&snapshot).unwrap()],
        )
        .unwrap();
        catalog.encode_network_batch(&batch).unwrap().scripts()[0].clone()
    }

    let mut fixture = Fixture::new();
    let despawned_id = fixture.network_id;
    let updated_id = NetworkEntityId::new(despawned_id.get() + 1).unwrap();
    let initial = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![despawned_id, updated_id],
        Vec::new(),
        Vec::new(),
        vec![
            encoded_snapshot(&fixture.catalog, despawned_id, 1),
            encoded_snapshot(&fixture.catalog, updated_id, 10),
        ],
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let despawned = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, despawned_id)
        .unwrap();
    let updated = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, updated_id)
        .unwrap();
    let slot = ScriptSlot::new(GCHandle(0xabc2), entity_bits(despawned), CallbackMask::NONE);
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(despawned, ScriptTypeId(SCRIPT_TYPE_ID), slot, 4)
        .unwrap();
    TEARDOWN_DISPATCHES.with(|count| count.set(0));
    TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
    TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(teardown_dispatch()),
    });
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));

    let update = EcsIrSnapshotBatch::new(
        NonZeroU64::new(2).unwrap(),
        Default::default(),
        Vec::new(),
        vec![despawned_id],
        Vec::new(),
        vec![encoded_snapshot(&fixture.catalog, updated_id, 20)],
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
        .unwrap();

    assert!(!fixture.world.is_alive(despawned));
    let fixed = managed_fixed_fields(&fixture.world, updated, SCRIPT_TYPE_ID);
    assert_eq!(i32::from_le_bytes(fixed.try_into().unwrap()), 20);
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
    let teardown_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
    let postcommit_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(postcommit_epoch > teardown_epoch);

    assert!(acacia_scripting_core::managed_dispatch::dispatch_controls(
        &mut fixture.world,
        &[
            acacia_scripting_core::managed_dispatch::DispatchControlBatch::Empty(
                acacia_scripting_core::script_packet::ScriptDispatchControl::PumpEvents,
            )
        ],
    ));
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
    let next_crossing_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
    assert!(next_crossing_epoch >= postcommit_epoch);
    assert!(next_crossing_epoch > teardown_epoch);
    assert_eq!(
        next_crossing_epoch,
        fixture.world.resource::<ScriptStorageEpoch>().get()
    );
}
