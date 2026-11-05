use super::*;

#[test]
fn reset_despawns_reserved_entity_before_first_snapshot() {
    let mut fixture = Fixture::new();
    let entity = fixture.world.spawn();
    fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            fixture.peer,
            fixture.network_id,
            entity,
            InboundEntityDomain::EcsIr,
        )
        .unwrap();
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
    assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
    assert!(!fixture.world.is_alive(entity));
    assert!(fixture.world.resource::<NetworkEntityMappings>().is_empty());
}

#[test]
fn reset_joins_despawns_then_publishes_a_postcommit_epoch() {
    #[derive(Default)]
    struct ObservedStorageEpochs(Vec<u64>);

    impl Resource for ObservedStorageEpochs {}

    fn observe_entity_removal(world: &mut World, _: Entity) {
        let revision = acacia_scripting_core::script_mutation::
            advance_or_join_script_storage_mutation_publication(world)
            .unwrap();
        world
            .resource_mut::<ObservedStorageEpochs>()
            .0
            .push(revision.get());
    }

    let mut fixture = Fixture::new();
    let second_network_id = NetworkEntityId::new(fixture.network_id.get() + 1).unwrap();
    let first = fixture.world.spawn();
    let second = fixture.world.spawn();
    fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            fixture.peer,
            fixture.network_id,
            first,
            InboundEntityDomain::EcsIr,
        )
        .unwrap();
    fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            fixture.peer,
            second_network_id,
            second,
            InboundEntityDomain::EcsIr,
        )
        .unwrap();
    fixture
        .world
        .insert_resource(ObservedStorageEpochs::default());
    fixture
        .world
        .register_despawn_observer(observe_entity_removal);
    fixture
        .world
        .insert_resource(ScriptTeardownObserverInstalled);

    assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 2);
    assert!(!fixture.world.is_alive(first));
    assert!(!fixture.world.is_alive(second));
    let observed = &fixture.world.resource::<ObservedStorageEpochs>().0;
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0], observed[1]);
    assert!(observed[0] < fixture.world.resource::<ScriptStorageEpoch>().get());
}

#[test]
fn reset_uses_installed_observer_without_double_firing_and_reaches_zero_budget() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture.install_managed_lifecycle();
    fixture.world.register_despawn_observer(|world, entity| {
        fire_entity_script_teardown(world, entity);
        world
            .resource_mut::<ManagedScriptStore>()
            .remove_entity(entity);
        fire_entity_reference_teardown(world, entity).unwrap();
    });
    fixture
        .world
        .insert_resource(ScriptTeardownObserverInstalled);
    assert_eq!(fixture.client.reference_mapping_count, 1);
    assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);
    assert!(!fixture.world.is_alive(entity));
    assert_eq!(fixture.client.reference_mapping_count, 0);
    assert!(fixture.client.reference_mappings.is_empty());
    TEARDOWN_DISPATCHES.with(|count| assert_eq!(count.get(), 2));
}

#[test]
fn ecs_ir_spawn_reuses_component_entity_and_clear_preserves_component_domain() {
    let mut fixture = ReferenceFixture::new();
    let entity = fixture.world.spawn();
    fixture
        .world
        .add_component(entity, ComponentDomainMarker(41));
    fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .insert(
            fixture.peer,
            fixture.network_id,
            entity,
            InboundEntityDomain::Components,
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
            .resolve_inbound(fixture.peer, fixture.network_id),
        Ok(Some(entity))
    );
    assert_eq!(fixture.world.resource::<NetworkEntityMappings>().len(), 1);
    assert!(has_managed_script(
        &fixture.world,
        entity,
        REFERENCE_SCRIPT_A
    ));
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .map(|table| table.len()),
        Some(1)
    );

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
        ComponentDomainMarker(41)
    );
    assert!(!has_managed_script(
        &fixture.world,
        entity,
        REFERENCE_SCRIPT_A
    ));
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .is_none()
    );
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
    let mappings = fixture.world.resource::<NetworkEntityMappings>();
    assert_eq!(
        mappings.inbound_state(
            fixture.peer,
            fixture.network_id,
            InboundEntityDomain::Components,
        ),
        Ok(Some(InboundEntityLeaseState::Active))
    );
    assert_eq!(
        mappings.inbound_state(fixture.peer, fixture.network_id, InboundEntityDomain::EcsIr,),
        Ok(None)
    );
    drop(mappings);
    let release = fixture
        .world
        .resource_mut::<NetworkEntityMappings>()
        .release_inbound(
            fixture.peer,
            fixture.network_id,
            InboundEntityDomain::Components,
        )
        .unwrap();
    assert!(release.physical_removed);
    assert!(fixture.world.despawn(entity));
    assert!(!fixture.world.is_alive(entity));
}
