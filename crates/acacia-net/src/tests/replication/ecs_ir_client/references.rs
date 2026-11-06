use super::*;

#[test]
fn shared_network_reference_identity_survives_cross_script_updates_without_churn() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let local_a = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
    let local_b = fixture.local_rid(entity, REFERENCE_SCRIPT_B);
    assert_eq!(local_a, local_b);
    assert_eq!(
        fixture.client.reference_mappings[&fixture.peer][&fixture.network_id]
            .resolve(NetworkReferenceId::new(700).unwrap()),
        Some(local_a)
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .len(),
        1
    );

    fixture
        .source
        .replace_fixed(fixture.source_id, 99_i32.to_le_bytes().to_vec())
        .unwrap();
    let update = fixture.batch(2, &[REFERENCE_SCRIPT_A], false);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update)
        .unwrap();
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_a);
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_B), local_a);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.get(local_a).unwrap().fixed(), 99_i32.to_le_bytes());
    let revision = table.revision();
    let graph_revision = table.graph_revision();
    drop(table);

    let identical = fixture.batch(3, &[REFERENCE_SCRIPT_A], false);
    fixture
        .client
        .apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &identical,
        )
        .unwrap();
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 1);
    assert_eq!(table.revision(), revision);
    assert_eq!(table.graph_revision(), graph_revision);
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_B), local_a);
}

#[test]
fn clear_peer_removes_network_reference_identity_but_preserves_local_reference_graph() {
    let mut fixture = ReferenceFixture::new();
    let (entity, local_id) = fixture.install_local_reference_entity();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_id);
    assert!(
        fixture
            .client
            .reference_mappings
            .get(&fixture.peer)
            .and_then(|entities| entities.get(&fixture.network_id))
            .is_some()
    );

    fixture
        .client
        .clear_peer(&mut fixture.world, fixture.peer)
        .unwrap();
    assert!(fixture.world.is_alive(entity));
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local_id);
    assert!(!has_managed_script(
        &fixture.world,
        entity,
        REFERENCE_SCRIPT_B
    ));
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .get(local_id)
            .is_some()
    );
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert!(fixture.client.reference_mappings.is_empty());
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
    assert_eq!(
        *fixture
            .world
            .get_component::<ComponentDomainMarker>(entity)
            .unwrap(),
        ComponentDomainMarker(73)
    );
}

#[test]
fn reserved_spawn_with_references_binds_and_hydrates_the_reserved_entity() {
    let mut fixture = ReferenceFixture::new();
    let reserved = fixture.world.spawn();
    fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            fixture.peer,
            fixture.network_id,
            reserved,
            InboundEntityDomain::EcsIr,
        )
        .unwrap();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id),
        Some(reserved)
    );
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
        Ok(Some(InboundEntityLeaseState::Active))
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(reserved)
            .unwrap()
            .entity(),
        Some(reserved)
    );
    assert_eq!(fixture.client.reference_mapping_count, 1);
}

#[test]
fn commit_preflight_rejects_reference_graph_change_without_losing_handle() {
    fn install_handle_before_commit(
        world: &mut World,
        callback: &mut dyn FnMut(&mut World),
    ) -> bool {
        let entity = PREFLIGHT_REFERENCE_ENTITY.with(Cell::get).unwrap();
        let reference_id = PREFLIGHT_REFERENCE_ID.with(Cell::get).unwrap();
        world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .unwrap()
            .try_install_gc_handle(reference_id, GCHandle(0xfeed))
            .unwrap();
        callback(world);
        true
    }

    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let reference_id = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
    PREFLIGHT_REFERENCE_ENTITY.with(|slot| slot.set(Some(entity)));
    PREFLIGHT_REFERENCE_ID.with(|slot| slot.set(Some(reference_id)));
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(install_handle_before_commit));
    let update = fixture.batch(2, &[REFERENCE_SCRIPT_A], false);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update,),
        Err(EcsIrClientApplyError::CommitInvariant(
            "reference table changed after preparation"
        ))
    ));
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0xfeed)
    );
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        NonZeroU64::new(1)
    );
    PREFLIGHT_REFERENCE_ENTITY.with(|slot| slot.set(None));
    PREFLIGHT_REFERENCE_ID.with(|slot| slot.set(None));
}

#[test]
fn batch_despawn_without_teardown_observer_fires_lifecycle_once() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    assert_eq!(fixture.client.reference_mapping_count, 1);
    let entity = fixture.install_managed_lifecycle();
    let despawn = EcsIrSnapshotBatch::new(
        NonZeroU64::new(2).unwrap(),
        Default::default(),
        Vec::new(),
        vec![fixture.network_id],
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &despawn)
        .unwrap();
    assert!(!fixture.world.is_alive(entity));
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert!(fixture.client.reference_mappings.is_empty());
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
    ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
}

#[test]
fn clear_peer_without_teardown_observer_retires_handles_and_releases_budget() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture.install_managed_lifecycle();
    assert_eq!(fixture.client.reference_mapping_count, 1);
    assert_eq!(
        fixture
            .client
            .clear_peer(&mut fixture.world, fixture.peer)
            .unwrap(),
        1
    );
    assert!(!fixture.world.is_alive(entity));
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert!(fixture.client.reference_mappings.is_empty());
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 3));
    ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
    let first_epoch = TEARDOWN_FIRST_STORAGE_EPOCH.with(Cell::get).unwrap();
    let last_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
    assert!(last_epoch >= first_epoch);
    assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > last_epoch);
    let reused = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &reused)
        .unwrap();
    assert_eq!(fixture.client.reference_mapping_count, 1);
}

#[test]
fn clear_peer_missing_retirement_dispatcher_is_explicit_and_atomic() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let local_id = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .unwrap()
        .try_install_gc_handle(local_id, GCHandle(0xbeef))
        .unwrap();
    assert!(matches!(
        fixture.client.clear_peer(&mut fixture.world, fixture.peer),
        Err(EcsIrClientApplyError::MissingRetirementDispatcher)
    ));
    assert!(fixture.world.is_alive(entity));
    assert_eq!(fixture.client.reference_mapping_count, 1);
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some()
    );
}
