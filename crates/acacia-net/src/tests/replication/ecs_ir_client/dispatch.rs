use super::*;

#[test]
fn dispatch_scope_brackets_the_entire_world_commit() {
    thread_local! {
        static SCOPE_ENTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn scope(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        let peer = ConnectionId(7);
        let network_id = NetworkEntityId::new(9).unwrap();
        assert!(
            world
                .resource::<NetworkEntityMappings>()
                .resolve(peer, network_id)
                .is_none()
        );
        SCOPE_ENTERED.with(|entered| {
            assert!(!entered.replace(true));
        });
        callback(world);
        let entity = world
            .resource::<NetworkEntityMappings>()
            .resolve(peer, network_id)
            .expect("commit must finish inside the dispatch scope");
        assert!(world.get_component::<PendingScriptFields>(entity).is_some());
        SCOPE_ENTERED.with(|entered| assert!(entered.replace(false)));
        true
    }

    let mut fixture = Fixture::new();
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(scope));
    let batch = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    SCOPE_ENTERED.with(|entered| assert!(!entered.get()));
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn client_state_is_published_before_dispatch_scope_flushes() {
    fn panic_after_commit(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        callback(world);
        panic!("scope flush failed after commit");
    }

    let mut fixture = Fixture::new();
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(panic_after_commit));
    let batch = fixture.snapshot_batch(1);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
    }));

    assert!(result.is_err());
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
    assert!(fixture.client.schema.is_some());
    assert!(fixture.client.known_peers.contains(&fixture.peer));
    assert_eq!(fixture.client.owned_script_count, 1);
    assert_eq!(fixture.client.script_ownership[&fixture.peer].len(), 1);
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some()
    );
}

#[test]
fn dispatch_scope_cannot_downgrade_a_transaction_panic_to_recoverable_error() {
    fn swallow_transaction_panic(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(world)));
        false
    }

    let mut fixture = Fixture::new();
    fixture.world.on_add(
        ComponentTypeId::of::<PendingScriptFields>(),
        ComponentHook {
            label: "panic_after_ecs_ir_commit",
            callback: Arc::new(|_, _| panic!("component hook failed after commit")),
        },
    );
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(swallow_transaction_panic));
    let batch = fixture.snapshot_batch(1);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
    }));

    assert!(result.is_err());
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some()
    );
}

#[test]
fn active_managed_dispatch_rejects_client_mutations_before_state_changes() {
    let mut fixture = Fixture::new();
    let serial = 47;
    fixture
        .world
        .insert_resource(ActiveManagedDispatchSerial::new(serial).expect("test serial is nonzero"));
    let batch = fixture.snapshot_batch(1);

    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch,),
        Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
    ));
    assert!(fixture.client.schema.is_none());
    assert!(fixture.client.last_applied.is_empty());
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );

    fixture
        .world
        .remove_resource::<ActiveManagedDispatchSerial>();
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    fixture
        .world
        .insert_resource(ActiveManagedDispatchSerial::new(serial).expect("test serial is nonzero"));

    assert!(matches!(
        fixture.client.clear_peer(&mut fixture.world, fixture.peer),
        Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
    ));
    assert!(matches!(
        fixture.client.reset(&mut fixture.world),
        Err(EcsIrClientApplyError::ManagedDispatchReentry { serial: 47 })
    ));
    assert!(fixture.world.is_alive(entity));
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
    assert!(fixture.client.known_peers.contains(&fixture.peer));
    assert_eq!(fixture.client.owned_script_count, 1);
}

#[test]
fn dispatch_scope_double_invoke_panics_after_one_commit() {
    fn double_invoke(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        callback(world);
        callback(world);
        true
    }

    let mut fixture = Fixture::new();
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(double_invoke));
    let batch = fixture.snapshot_batch(1);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
    }));
    assert!(result.is_err());
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .peer_len(fixture.peer),
        1
    );
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn dispatch_scope_invoke_then_reject_panics_after_one_commit() {
    fn invoke_then_reject(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
        callback(world);
        false
    }

    let mut fixture = Fixture::new();
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(invoke_then_reject));
    let batch = fixture.snapshot_batch(1);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
    }));

    assert!(result.is_err());
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .peer_len(fixture.peer),
        1
    );
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
}

#[test]
fn managed_dispatch_without_scope_rejects_before_state_changes() {
    let mut fixture = Fixture::new();
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(teardown_dispatch()),
    });
    let batch = fixture.snapshot_batch(1);

    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch,),
        Err(EcsIrClientApplyError::MissingDispatchScope)
    ));
    assert!(fixture.client.schema.is_none());
    assert!(fixture.client.last_applied.is_empty());
    assert!(fixture.client.known_peers.is_empty());
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert!(fixture.client.reference_mappings.is_empty());
    assert_eq!(fixture.client.owned_script_count, 0);
    assert!(fixture.client.script_ownership.is_empty());
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
}

#[test]
fn callback_free_dispatcher_without_scope_keeps_headless_apply_enabled() {
    let mut fixture = Fixture::new();
    fixture.world.insert_resource(ScriptDispatcher::new());
    let batch = fixture.snapshot_batch(1);

    let ack = fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();

    assert_eq!(ack.sequence(), NonZeroU64::MIN);
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_some()
    );
}

#[test]
fn commit_preflight_rejects_scope_mutation_before_applying_entity_state() {
    fn change_mapping_during_scope(
        world: &mut World,
        callback: &mut dyn FnMut(&mut World),
    ) -> bool {
        let peer = ConnectionId(7);
        let network_id = NetworkEntityId::new(9).unwrap();
        let release = world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(peer, network_id, InboundEntityDomain::EcsIr)
            .unwrap();
        callback(world);
        world
            .resource_mut::<NetworkEntityMappings>()
            .insert(peer, network_id, release.entity, InboundEntityDomain::EcsIr)
            .unwrap();
        true
    }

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
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(change_mapping_during_scope));
    let update = fixture.snapshot_batch_with_health(2, 35, false);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update,),
        Err(EcsIrClientApplyError::CommitInvariant(
            "entity plan target changed after preparation"
        ))
    ));
    let fixed = managed_fixed_fields(&fixture.world, entity, SCRIPT_TYPE_ID);
    assert_eq!(i32::from_le_bytes(fixed.try_into().unwrap()), 120);
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        NonZeroU64::new(1)
    );
}

#[test]
fn storage_publication_rejects_attachment_adoption_inside_dispatch_scope() {
    fn adopt_attachment_during_scope(
        world: &mut World,
        callback: &mut dyn FnMut(&mut World),
    ) -> bool {
        let peer = ConnectionId(7);
        let network_id = NetworkEntityId::new(9).unwrap();
        let entity = world
            .resource::<NetworkEntityMappings>()
            .resolve(peer, network_id)
            .unwrap();
        let slot = ScriptSlot::new(
            GCHandle(0xface),
            super::entity_bits(entity),
            CallbackMask::NONE,
        );
        world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, ScriptTypeId(SCRIPT_TYPE_ID), slot, 4)
            .unwrap();
        callback(world);
        true
    }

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
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(adopt_attachment_during_scope));

    let update = fixture.snapshot_batch_with_health(2, 35, false);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &update,),
        Err(EcsIrClientApplyError::CommitInvariant(
            "managed script topology changed after preparation"
        ))
    ));
    {
        let store = fixture.world.resource::<ManagedScriptStore>();
        let entry = store.get(entity, ScriptTypeId(SCRIPT_TYPE_ID)).unwrap();
        assert_eq!(entry.slot().gc_handle, 0xface);
        assert_eq!(entry.fixed_fields(), 120_i32.to_le_bytes());
    }
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        NonZeroU64::new(1)
    );
}

#[test]
fn rejected_dispatch_scope_leaves_world_and_client_state_unchanged() {
    fn reject(_: &mut World, _: &mut dyn FnMut(&mut World)) -> bool {
        false
    }

    let mut fixture = Fixture::new();
    fixture
        .world
        .insert_resource(ScriptDispatchScope::new(reject));
    let batch = fixture.snapshot_batch(1);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch,),
        Err(EcsIrClientApplyError::DispatchScopeRejected)
    ));
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    assert!(fixture.client.reference_mappings.is_empty());
    assert!(fixture.client.schema.is_none());
}
