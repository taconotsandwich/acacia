use super::*;

#[test]
fn incoming_dependent_stages_nonreplicated_requirement_with_defaults() {
    let mut fixture = RequiredFixture::new();
    let batch = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let pending = fixture
        .world
        .get_component::<PendingScriptFields>(entity)
        .unwrap();
    assert_eq!(
        pending.origin("Game.Required"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert_eq!(
        pending.origin("Game.Dependent"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert_eq!(
        managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
        41_i32.to_le_bytes()
    );
}

#[test]
fn automatic_prerequisite_cannot_be_removed_as_a_direct_network_script() {
    let mut fixture = RequiredFixture::new();
    let initial = fixture.dependent_batch(1);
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
        vec![EcsIrScriptKey::new(fixture.network_id, REQUIRED_SCRIPT_TYPE_ID).unwrap()],
        Vec::new(),
    )
    .unwrap();
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal,),
        Err(EcsIrClientApplyError::Script(
            crate::replication::script::ScriptReplicationError::UnknownScriptSchema {
                script_type_id: REQUIRED_SCRIPT_TYPE_ID,
            }
        ))
    ));
    assert!(
        fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .unwrap()
            .origin("Game.Required")
            .is_some()
    );
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn removing_direct_script_prunes_orphaned_automatic_requirements() {
    let mut fixture = RequiredFixture::new();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
    assert_eq!(ownership.direct, BTreeSet::from([DEPENDENT_SCRIPT_TYPE_ID]));
    assert_eq!(
        ownership.automatic,
        BTreeSet::from([REQUIRED_SCRIPT_TYPE_ID])
    );
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(teardown_dispatch()),
    });
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
    for (script_type_id, gc_handle) in [
        (REQUIRED_SCRIPT_TYPE_ID, 0xc001),
        (DEPENDENT_SCRIPT_TYPE_ID, 0xc002),
    ] {
        let slot = ScriptSlot::new(
            GCHandle(gc_handle),
            super::entity_bits(entity),
            CallbackMask::NONE,
        );
        assert!(
            fixture
                .world
                .resource_mut::<ManagedScriptStore>()
                .adopt_neutralized(entity, ScriptTypeId(script_type_id), slot, 4)
                .unwrap()
        );
    }
    TEARDOWN_STORAGE.with(|observed| observed.borrow_mut().clear());
    acacia_scripting_core::ffi::world_ptr::enter_world(&mut fixture.world, |scope| {
        let removal = EcsIrSnapshotBatch::new(
            NonZeroU64::new(2).unwrap(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            vec![EcsIrScriptKey::new(fixture.network_id, DEPENDENT_SCRIPT_TYPE_ID).unwrap()],
            Vec::new(),
        )
        .unwrap();
        scope.with_mut(|world| {
            fixture
                .client
                .apply_snapshot(world, fixture.peer, &fixture.catalog, &removal)
                .unwrap();
        });
    })
    .expect("no world is bound");
    TEARDOWN_STORAGE.with(|observed| {
        assert_eq!(
            observed.borrow().as_slice(),
            [
                (
                    DEPENDENT_SCRIPT_TYPE_ID,
                    vec![REQUIRED_SCRIPT_TYPE_ID, DEPENDENT_SCRIPT_TYPE_ID],
                ),
                (REQUIRED_SCRIPT_TYPE_ID, vec![REQUIRED_SCRIPT_TYPE_ID]),
            ]
        );
    });
    assert!(!has_managed_script(
        &fixture.world,
        entity,
        REQUIRED_SCRIPT_TYPE_ID
    ));
    assert!(
        fixture
            .world
            .get_component::<PendingScriptFields>(entity)
            .is_none()
    );
    assert!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .is_none()
    );
    assert_eq!(fixture.client.owned_script_count, 0);
    assert_eq!(
        fixture.client.script_ownership[&fixture.peer][&fixture.network_id],
        ScriptOwnership::default()
    );
}

#[test]
fn local_requirement_root_demotes_automatic_script_before_direct_removal() {
    let mut fixture = RequiredFixture::new();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    fixture.attach_local_root(entity);
    let removal = EcsIrSnapshotBatch::new(
        NonZeroU64::new(2).unwrap(),
        Default::default(),
        Vec::new(),
        Vec::new(),
        vec![EcsIrScriptKey::new(fixture.network_id, DEPENDENT_SCRIPT_TYPE_ID).unwrap()],
        Vec::new(),
    )
    .unwrap();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &removal)
        .unwrap();
    let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
    assert_eq!(ownership, &ScriptOwnership::default());
    assert!(has_managed_script(
        &fixture.world,
        entity,
        REQUIRED_SCRIPT_TYPE_ID
    ));
    assert!(has_managed_script(
        &fixture.world,
        entity,
        LOCAL_ROOT_SCRIPT_TYPE_ID
    ));
    let pending = fixture
        .world
        .get_component::<PendingScriptFields>(entity)
        .unwrap();
    assert_eq!(
        pending.origin("Game.Required"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert_eq!(
        pending.origin("Game.LocalRoot"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert!(pending.origin("Game.Dependent").is_none());
}

#[test]
fn clear_peer_preserves_local_requirement_storage_and_dynamic_values() {
    let mut fixture = RequiredFixture::new();
    let entity = fixture.install_local_required_entity();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let ownership = &fixture.client.script_ownership[&fixture.peer][&fixture.network_id];
    assert_eq!(ownership.direct, BTreeSet::from([DEPENDENT_SCRIPT_TYPE_ID]));
    assert!(ownership.automatic.is_empty());

    assert_eq!(
        fixture
            .client
            .clear_peer(&mut fixture.world, fixture.peer)
            .unwrap(),
        1
    );
    assert!(fixture.world.is_alive(entity));
    assert_eq!(
        *fixture
            .world
            .get_component::<ComponentDomainMarker>(entity)
            .unwrap(),
        ComponentDomainMarker(91)
    );
    assert_eq!(
        managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
        303_i32.to_le_bytes()
    );
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .unwrap()
            .get(REQUIRED_SCRIPT_TYPE_ID, "LocalName")
            .unwrap()
            .bytes,
        string_payload("local-value")
    );
    let pending = fixture
        .world
        .get_component::<PendingScriptFields>(entity)
        .unwrap();
    assert_eq!(
        pending.origin("Game.Required"),
        Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    );
    assert!(pending.origin("Game.Dependent").is_none());
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .inbound_state(
                fixture.peer,
                fixture.network_id,
                InboundEntityDomain::Components,
            ),
        Ok(Some(InboundEntityLeaseState::Active))
    );
}

#[test]
fn reset_preserves_local_script_state_on_shared_physical_entities() {
    let mut fixture = RequiredFixture::new();
    let entity = fixture.install_local_required_entity();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
    assert!(fixture.world.is_alive(entity));
    assert!(has_managed_script(
        &fixture.world,
        entity,
        REQUIRED_SCRIPT_TYPE_ID
    ));
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(entity)
            .unwrap()
            .get(REQUIRED_SCRIPT_TYPE_ID, "LocalName")
            .unwrap()
            .bytes,
        string_payload("local-value")
    );
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .inbound_state(
                fixture.peer,
                fixture.network_id,
                InboundEntityDomain::Components,
            ),
        Ok(Some(InboundEntityLeaseState::Active))
    );
}

#[test]
fn incoming_direct_script_rejects_preexisting_local_storage_atomically() {
    let mut fixture = RequiredFixture::new();
    let entity = fixture.install_local_required_entity();
    fixture.attach_local_dependent(entity);
    let batch = fixture.dependent_batch(1);
    assert!(matches!(
        fixture.client.apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &batch,
        ),
        Err(EcsIrClientApplyError::LocalScriptCollision {
            entity: collision_entity,
            script_type_id: DEPENDENT_SCRIPT_TYPE_ID,
        }) if collision_entity == fixture.network_id
    ));
    assert!(fixture.world.is_alive(entity));
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
        Ok(None)
    );
    assert_eq!(
        managed_fixed_fields(&fixture.world, entity, REQUIRED_SCRIPT_TYPE_ID),
        303_i32.to_le_bytes()
    );
    assert_eq!(
        managed_fixed_fields(&fixture.world, entity, DEPENDENT_SCRIPT_TYPE_ID),
        909_i32.to_le_bytes()
    );
}

#[test]
fn final_physical_despawn_tears_down_retained_local_script_once() {
    let mut fixture = RequiredFixture::new();
    let entity = fixture.install_local_required_entity();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let release = fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .release_inbound(
            fixture.peer,
            fixture.network_id,
            InboundEntityDomain::Components,
        )
        .unwrap();
    assert!(!release.physical_removed);
    TEARDOWN_DISPATCHES.with(|count| count.set(0));
    ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(0));
    TEARDOWN_FIRST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
    TEARDOWN_LAST_STORAGE_EPOCH.with(|epoch| epoch.set(None));
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(teardown_dispatch()),
    });
    fixture.world.insert_resource(ScriptStorageEpoch::default());
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(exact_once_dispatch_scope));
    let slot = ScriptSlot::new(
        GCHandle(0xabc1),
        super::entity_bits(entity),
        CallbackMask::NONE,
    );
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(entity, ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), slot, 4)
        .unwrap();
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
    assert!(!has_managed_script(
        &fixture.world,
        entity,
        REQUIRED_SCRIPT_TYPE_ID
    ));
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
    ENTITY_DESTROYED_DISPATCHES.with(|count| assert_eq!(count.get(), 1));
    let teardown_epoch = TEARDOWN_LAST_STORAGE_EPOCH.with(Cell::get).unwrap();
    assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > teardown_epoch);
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
}
