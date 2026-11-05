use super::*;

#[test]
fn sequence_is_strict_and_replays_are_terminal() {
    let peer = ConnectionId(4);
    let mut client = EcsIrClientReplication::default();
    assert!(matches!(
        client.validate_sequence(peer, NonZeroU64::new(2).unwrap()),
        Err(EcsIrClientApplyError::SequenceGap { .. })
    ));
    client.last_applied.insert(peer, NonZeroU64::MIN);
    assert!(matches!(
        client.validate_sequence(peer, NonZeroU64::MIN),
        Err(EcsIrClientApplyError::SequenceReplay { .. })
    ));
    assert!(
        client
            .validate_sequence(peer, NonZeroU64::new(2).unwrap())
            .is_ok()
    );
}

#[test]
fn aggregate_reference_budget_rejects_limit_then_releases_and_reuses_capacity() {
    assert!(matches!(
        project_reference_mapping_count(
            MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
            [(0, 1)],
        ),
        Err(EcsIrClientApplyError::ReferenceMappingLimit {
            limit: MAX_ECS_IR_CLIENT_NETWORK_REFERENCES,
            actual,
        }) if actual == MAX_ECS_IR_CLIENT_NETWORK_REFERENCES + 1
    ));
    let released =
        project_reference_mapping_count(MAX_ECS_IR_CLIENT_NETWORK_REFERENCES, [(32, 0)]).unwrap();
    assert_eq!(released, MAX_ECS_IR_CLIENT_NETWORK_REFERENCES - 32);
    let reused = project_reference_mapping_count(released, [(0, 32)]).unwrap();
    assert_eq!(reused, MAX_ECS_IR_CLIENT_NETWORK_REFERENCES);
}

#[test]
fn aggregate_owned_script_budget_is_checked_with_release_reuse() {
    assert!(matches!(
        project_owned_script_count(MAX_ECS_IR_CLIENT_OWNED_SCRIPTS, [(0, 1)]),
        Err(EcsIrClientApplyError::OwnedScriptLimit {
            limit: MAX_ECS_IR_CLIENT_OWNED_SCRIPTS,
            actual,
        }) if actual == MAX_ECS_IR_CLIENT_OWNED_SCRIPTS + 1
    ));
    let released = project_owned_script_count(MAX_ECS_IR_CLIENT_OWNED_SCRIPTS, [(64, 0)]).unwrap();
    assert_eq!(released, MAX_ECS_IR_CLIENT_OWNED_SCRIPTS - 64);
    assert_eq!(
        project_owned_script_count(released, [(0, 64)]).unwrap(),
        MAX_ECS_IR_CLIENT_OWNED_SCRIPTS
    );
}

#[test]
fn reference_count_divergence_rejects_before_world_or_client_mutation() {
    let mut fixture = ReferenceFixture::new();
    fixture.client.reference_mapping_count = MAX_ECS_IR_CLIENT_NETWORK_REFERENCES;
    let batch = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch,),
        Err(EcsIrClientApplyError::CommitInvariant(
            "client reference mapping count diverged"
        ))
    ));
    assert_eq!(
        fixture.client.reference_mapping_count,
        MAX_ECS_IR_CLIENT_NETWORK_REFERENCES
    );
    assert!(fixture.client.reference_mappings.is_empty());
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
}

#[test]
fn compiled_schema_cache_invalidates_for_same_revision_different_digest() {
    let mut first = Fixture::new_with_health_field("Health");
    let mut second = Fixture::new_with_health_field("Armor");
    second.peer = ConnectionId(70);
    second.network_id = NetworkEntityId::new(71).unwrap();
    assert_eq!(
        first.catalog.registration_revision(),
        second.catalog.registration_revision()
    );
    assert_ne!(
        first.catalog.schema().digest(),
        second.catalog.schema().digest()
    );
    let mut client = EcsIrClientReplication::default();
    let first_batch = first.snapshot_batch(1);
    client
        .apply_snapshot(&mut first.world, first.peer, &first.catalog, &first_batch)
        .unwrap();
    let first_key = client.schema.as_ref().unwrap().key;
    let second_batch = second.snapshot_batch(1);
    client
        .apply_snapshot(
            &mut second.world,
            second.peer,
            &second.catalog,
            &second_batch,
        )
        .unwrap();
    let second_key = client.schema.as_ref().unwrap().key;
    assert_eq!(
        first_key.registration_revision,
        second_key.registration_revision
    );
    assert_ne!(first_key.schema_digest, second_key.schema_digest);
}

#[test]
fn failed_batch_does_not_publish_compiled_schema() {
    let mut fixture = Fixture::new();
    let batch = fixture.snapshot_batch_with_health(1, 120, false);

    assert!(matches!(
        fixture.client.apply_snapshot(
            &mut fixture.world,
            fixture.peer,
            &fixture.catalog,
            &batch,
        ),
        Err(EcsIrClientApplyError::UnknownNetworkEntity(network_id))
            if network_id == fixture.network_id
    ));
    assert!(fixture.client.schema.is_none());
    assert!(fixture.client.known_peers.is_empty());
    assert!(fixture.client.last_applied.is_empty());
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
fn required_component_change_advances_revision_and_rebuilds_client_plan() {
    let mut fixture = RequiredFixture::new();
    let initial = fixture.dependent_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let first_key = fixture.client.schema.as_ref().unwrap().key;
    fixture
        .world
        .resource_mut::<ScriptTypeMap>()
        .set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
    let next_catalog = discover_script_replication_catalog(
        &fixture.world.resource::<FieldMapResource>(),
        &*fixture.world.resource::<ScriptTypeMap>(),
    )
    .unwrap();
    assert_eq!(
        next_catalog.registration_revision(),
        first_key.registration_revision + 1
    );
    let empty = EcsIrSnapshotBatch::new(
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
        .apply_snapshot(&mut fixture.world, fixture.peer, &next_catalog, &empty)
        .unwrap();
    let schema = fixture.client.schema.as_ref().unwrap();
    assert_eq!(
        schema.key.registration_revision,
        first_key.registration_revision + 1
    );
    assert_eq!(
        schema
            .requirements
            .closure([DEPENDENT_SCRIPT_TYPE_ID])
            .unwrap(),
        BTreeSet::from([DEPENDENT_SCRIPT_TYPE_ID])
    );
}

#[test]
fn required_script_cycle_is_rejected_before_world_mutation() {
    let mut fixture = RequiredFixture::new();
    {
        let types = fixture.world.resource_mut::<ScriptTypeMap>();
        types.set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
        types.set_required_components(
            ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID),
            vec![ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID)],
        );
    }
    let catalog = discover_script_replication_catalog(
        &fixture.world.resource::<FieldMapResource>(),
        &*fixture.world.resource::<ScriptTypeMap>(),
    )
    .unwrap();
    let batch = fixture.dependent_batch(1);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &catalog, &batch,),
        Err(EcsIrClientApplyError::RequiredScriptCycle { .. })
    ));
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
}

#[test]
fn unknown_required_script_is_rejected_before_world_mutation() {
    let mut fixture = RequiredFixture::new();
    let unknown = ScriptTypeId(0xdead_beef_dead_beef);
    {
        let types = fixture.world.resource_mut::<ScriptTypeMap>();
        types.set_required_components(ScriptTypeId(DEPENDENT_SCRIPT_TYPE_ID), Vec::new());
        types.set_required_components(ScriptTypeId(REQUIRED_SCRIPT_TYPE_ID), vec![unknown]);
    }
    let catalog = discover_script_replication_catalog(
        &fixture.world.resource::<FieldMapResource>(),
        &*fixture.world.resource::<ScriptTypeMap>(),
    )
    .unwrap();
    let batch = fixture.dependent_batch(1);
    assert!(matches!(
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &catalog, &batch,),
        Err(EcsIrClientApplyError::UnknownRequiredScript {
            script_type_id: REQUIRED_SCRIPT_TYPE_ID,
            required_type_id: 0xdead_beef_dead_beef,
        })
    ));
    assert!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id)
            .is_none()
    );
}

#[test]
fn clear_peer_rejects_reference_count_divergence_before_world_mutation() {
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
    fixture.client.reference_mapping_count = 0;
    assert!(matches!(
        fixture.client.clear_peer(&mut fixture.world, fixture.peer),
        Err(EcsIrClientApplyError::CommitInvariant(
            "client reference mapping count diverged"
        ))
    ));
    assert!(fixture.world.is_alive(entity));
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        NonZeroU64::new(1)
    );
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id),
        Some(entity)
    );
}

#[test]
fn clear_peer_rejects_owned_script_count_divergence_before_world_mutation() {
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
    fixture.client.owned_script_count = 0;
    assert!(matches!(
        fixture.client.clear_peer(&mut fixture.world, fixture.peer),
        Err(EcsIrClientApplyError::CommitInvariant(
            "client script ownership count diverged"
        ))
    ));
    assert!(fixture.world.is_alive(entity));
    assert!(has_managed_script(&fixture.world, entity, SCRIPT_TYPE_ID));
    assert_eq!(
        fixture.client.last_applied(fixture.peer),
        Some(NonZeroU64::MIN)
    );
    assert_eq!(
        fixture
            .world
            .resource::<NetworkEntityMappings>()
            .resolve(fixture.peer, fixture.network_id),
        Some(entity)
    );
}
