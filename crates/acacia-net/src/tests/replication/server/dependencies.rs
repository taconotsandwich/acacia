use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn aggregate_budget_projection_has_exact_boundary_and_replacement_semantics() {
    assert_eq!(
        projected_replacement_count(MAX_REPLICATION_SERVER_RETAINED_ENTITIES, 1, 1,),
        Ok(MAX_REPLICATION_SERVER_RETAINED_ENTITIES)
    );
    assert_eq!(
        projected_replacement_count(MAX_REPLICATION_SERVER_RETAINED_ENTITIES, 0, 1,),
        Ok(MAX_REPLICATION_SERVER_RETAINED_ENTITIES + 1)
    );
    assert_eq!(
        projected_replacement_count(MAX_REPLICATION_SERVER_RETAINED_SCRIPTS, 7, 3,),
        Ok(MAX_REPLICATION_SERVER_RETAINED_SCRIPTS - 4)
    );
}

#[test]
fn removing_peer_releases_aggregate_baseline_budget_for_reuse() {
    let mut fixture = fixture();
    let first = ConnectionId(7);
    let second = ConnectionId(8);
    let bridge = bridge_with(&[first, second]);
    let mut server = ServerReplication::new();

    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[first],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    take_message(&bridge);
    assert_eq!(server.retained_entities, 1);
    assert_eq!(server.retained_scripts, 1);

    assert!(server.remove_peer(first));
    assert_eq!(server.retained_entities, 0);
    assert_eq!(server.retained_scripts, 0);

    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[second],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    take_message(&bridge);
    assert_eq!(server.retained_entities, 1);
    assert_eq!(server.retained_scripts, 1);
    assert_retained_counts(&server);
}

#[test]
fn stale_cursor_cannot_rotate_new_dependencies_behind_known_updates() {
    let entity = NetworkEntityId::new(1).unwrap();
    let dependent = NetworkScriptKey::new(entity, 1).unwrap();
    let prerequisite = NetworkScriptKey::new(entity, 2).unwrap();
    let known_update = NetworkScriptKey::new(entity, 3).unwrap();
    let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new()), (3, Vec::new())]);
    let current = current_scripts(dependencies, &[dependent, prerequisite, known_update]);
    let baseline = PeerBaseline {
        owners: BTreeMap::new(),
        scripts: BTreeMap::from([(known_update, SentScript::new(1, 1, None))]),
        script_scan_cursor: Some(dependent),
        ..PeerBaseline::default()
    };

    assert_eq!(
        order_peer_snapshot_candidates(
            &current,
            &BTreeSet::from([dependent, prerequisite, known_update]),
            &baseline,
        ),
        vec![prerequisite, dependent, known_update]
    );
}

#[test]
fn updates_go_on_after_the_scan_cursor_while_its_script_exists() {
    let keys = [1, 2, 3].map(|id| NetworkScriptKey::new(NetworkEntityId::new(id).unwrap(), 1).unwrap());
    let baseline = PeerBaseline {
        scripts: keys.map(|key| (key, SentScript::new(1, 1, None))).into(),
        script_scan_cursor: Some(keys[0]),
        ..PeerBaseline::default()
    };
    let dependencies = BTreeMap::from([(1, Vec::new())]);

    let candidates = BTreeSet::from(keys);
    let current = current_scripts(dependencies.clone(), &keys);
    assert_eq!(
        order_peer_snapshot_candidates(&current, &candidates, &baseline),
        [keys[1], keys[2], keys[0]]
    );

    let candidates = BTreeSet::from([keys[1], keys[2]]);
    let baseline = PeerBaseline {
        script_scan_cursor: Some(NetworkScriptKey::new(keys[1].entity(), 1).unwrap()),
        ..baseline
    };
    let current = current_scripts(dependencies.clone(), &keys);
    assert_eq!(
        order_peer_snapshot_candidates(&current, &candidates, &baseline),
        [keys[2], keys[1]]
    );
    let current = current_scripts(dependencies, &[keys[0], keys[2]]);
    let candidates = BTreeSet::from([keys[0], keys[2]]);
    assert_eq!(
        order_peer_snapshot_candidates(&current, &candidates, &baseline),
        [keys[0], keys[2]]
    );
}

#[test]
fn a_rank_orders_scripts_as_sorting_them_together_does() {
    let dependencies = BTreeMap::from([
        (1, vec![4]),
        (2, Vec::new()),
        (3, vec![2, 5]),
        (4, Vec::new()),
        (5, vec![6]),
        (6, Vec::new()),
    ]);
    let entities: [&[u64]; 4] = [&[1, 2, 3, 4, 5, 6], &[2, 4], &[1, 2, 4], &[2, 3, 5, 6]];
    let keys = entities
        .iter()
        .zip(1..)
        .flat_map(|(types, id)| {
            let entity = NetworkEntityId::new(id).unwrap();
            types
                .iter()
                .map(move |script_type| NetworkScriptKey::new(entity, *script_type).unwrap())
        })
        .collect::<Vec<_>>();
    let current = current_scripts(dependencies.clone(), &keys);
    let mut ranked = keys.clone();
    ranked.sort_unstable_by_key(|key| std::cmp::Reverse(*key));
    ranked.sort_unstable_by_key(|key| current.rank(*key));
    let sorted = order_script_keys(
        keys.into_iter().collect(),
        &dependencies,
        ScriptDependencyDirection::PrerequisitesFirst,
    );
    assert_eq!(ranked, sorted.unwrap());
}

#[test]
fn script_types_that_require_each_other_have_no_rank() {
    assert_eq!(
        CurrentScripts::new(BTreeMap::from([(1, vec![2]), (2, vec![1])])).err(),
        Some(ServerReplicationError::ScriptDependencyCycle)
    );
}

#[test]
fn byte_boundary_splits_transitive_replicated_prerequisite_before_inverse_id_dependent() {
    let catalog = chunk_catalog(2);
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let entity = NetworkEntityId::new(1).unwrap();
    let dependent = NetworkScriptKey::new(entity, 1).unwrap();
    let prerequisite = NetworkScriptKey::new(entity, 2).unwrap();
    let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new())]);
    let order = order_script_keys(
        BTreeSet::from([dependent, prerequisite]),
        &dependencies,
        ScriptDependencyDirection::PrerequisitesFirst,
    )
    .unwrap();
    assert_eq!(order, vec![prerequisite, dependent]);

    let mut baseline = PeerBaseline::default();
    let time = crate::replication::SnapshotTime {
        tick: u64::MAX,
        elapsed_nanos: 123_456_789,
    };
    let mut pending = PendingChunk::new(time);
    pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 4 - chunk_snapshot(&catalog, prerequisite).len();
    let mut report = PeerEmission { chunks: 0, bytes: 0 };
    for key in order {
        let bytes = chunk_snapshot(&catalog, key);
        push_change(
            Change::Script(key, SentScript::new(1, 1, None), bytes, None),
            peer,
            &mut baseline,
            &mut pending,
            &bridge,
            &mut report,
            &catalog,
        )
        .unwrap();
    }

    assert_eq!(report.chunks, 1);
    assert_eq!(baseline.scripts.keys().copied().collect::<Vec<_>>(), vec![prerequisite]);
    let (_, ReplicationMessage::Snapshot(first)) = take_message(&bridge) else {
        panic!("expected prerequisite snapshot")
    };
    assert_eq!(snapshot_keys(&catalog, &first), [prerequisite]);
    assert_eq!(first.time(), time);

    flush_chunk(peer, &mut baseline, &mut pending, &bridge, &mut report, &catalog).unwrap();
    let (_, ReplicationMessage::Snapshot(second)) = take_message(&bridge) else {
        panic!("expected dependent snapshot")
    };
    assert_eq!(snapshot_keys(&catalog, &second), [dependent]);
    assert_eq!(second.time(), time);
    assert_eq!(second.sequence(), NonZeroU64::new(2).unwrap());
}

#[test]
fn byte_boundary_splits_inverse_id_dependent_removal_before_transitive_prerequisite() {
    let catalog = chunk_catalog(2);
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let entity = NetworkEntityId::new(1).unwrap();
    let prerequisite = NetworkScriptKey::new(entity, 1).unwrap();
    let dependent = NetworkScriptKey::new(entity, 2).unwrap();
    let dependencies = BTreeMap::from([(1, Vec::new()), (2, vec![1])]);
    let order = order_script_keys(
        BTreeSet::from([prerequisite, dependent]),
        &dependencies,
        ScriptDependencyDirection::DependentsFirst,
    )
    .unwrap();
    assert_eq!(order, vec![dependent, prerequisite]);

    let mut baseline = PeerBaseline {
        initialized: true,
        known_entities: BTreeSet::from([entity]),
        scripts: BTreeMap::from([
            (prerequisite, SentScript::new(1, 1, None)),
            (dependent, SentScript::new(1, 1, None)),
        ]),
        ..PeerBaseline::default()
    };
    let mut pending = PendingChunk::new(Default::default());
    pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 16;
    let mut report = PeerEmission { chunks: 0, bytes: 0 };
    for key in order {
        push_change(
            Change::Remove(key),
            peer,
            &mut baseline,
            &mut pending,
            &bridge,
            &mut report,
            &catalog,
        )
        .unwrap();
    }

    assert_eq!(report.chunks, 1);
    assert_eq!(baseline.scripts.keys().copied().collect::<Vec<_>>(), vec![prerequisite]);
    let (_, ReplicationMessage::Snapshot(first)) = take_message(&bridge) else {
        panic!("expected dependent removal")
    };
    assert_eq!(first.removed_scripts(), &[dependent]);

    flush_chunk(peer, &mut baseline, &mut pending, &bridge, &mut report, &catalog).unwrap();
    let (_, ReplicationMessage::Snapshot(second)) = take_message(&bridge) else {
        panic!("expected prerequisite removal")
    };
    assert_eq!(second.removed_scripts(), &[prerequisite]);
    assert_eq!(second.sequence(), NonZeroU64::new(2).unwrap());
}

#[test]
fn inverse_id_dependency_pairs_are_canonicalized_within_atomic_batches() {
    let catalog = chunk_catalog(2);
    let peer = ConnectionId(7);
    let entity = NetworkEntityId::new(1).unwrap();
    let add_dependent = NetworkScriptKey::new(entity, 1).unwrap();
    let add_prerequisite = NetworkScriptKey::new(entity, 2).unwrap();
    let add_dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new())]);
    let add_order = order_script_keys(
        BTreeSet::from([add_dependent, add_prerequisite]),
        &add_dependencies,
        ScriptDependencyDirection::PrerequisitesFirst,
    )
    .unwrap();
    let add_bridge = bridge_with(&[peer]);
    let mut add_baseline = PeerBaseline::default();
    let mut add_pending = PendingChunk::new(Default::default());
    let mut add_report = PeerEmission { chunks: 0, bytes: 0 };
    for key in add_order {
        let bytes = chunk_snapshot(&catalog, key);
        push_change(
            Change::Script(key, SentScript::new(1, 1, None), bytes, None),
            peer,
            &mut add_baseline,
            &mut add_pending,
            &add_bridge,
            &mut add_report,
            &catalog,
        )
        .unwrap();
    }
    assert_eq!(add_report.chunks, 0);
    flush_chunk(
        peer,
        &mut add_baseline,
        &mut add_pending,
        &add_bridge,
        &mut add_report,
        &catalog,
    )
    .unwrap();
    let (_, ReplicationMessage::Snapshot(add_batch)) = take_message(&add_bridge) else {
        panic!("expected atomic addition batch")
    };
    assert_eq!(snapshot_keys(&catalog, &add_batch), [add_dependent, add_prerequisite]);

    let remove_prerequisite = NetworkScriptKey::new(entity, 1).unwrap();
    let remove_dependent = NetworkScriptKey::new(entity, 2).unwrap();
    let remove_dependencies = BTreeMap::from([(1, Vec::new()), (2, vec![1])]);
    let remove_order = order_script_keys(
        BTreeSet::from([remove_prerequisite, remove_dependent]),
        &remove_dependencies,
        ScriptDependencyDirection::DependentsFirst,
    )
    .unwrap();
    let remove_bridge = bridge_with(&[peer]);
    let mut remove_baseline = PeerBaseline {
        initialized: true,
        known_entities: BTreeSet::from([entity]),
        scripts: BTreeMap::from([
            (remove_prerequisite, SentScript::new(1, 1, None)),
            (remove_dependent, SentScript::new(1, 1, None)),
        ]),
        ..PeerBaseline::default()
    };
    let mut remove_pending = PendingChunk::new(Default::default());
    let mut remove_report = PeerEmission { chunks: 0, bytes: 0 };
    for key in remove_order {
        push_change(
            Change::Remove(key),
            peer,
            &mut remove_baseline,
            &mut remove_pending,
            &remove_bridge,
            &mut remove_report,
            &catalog,
        )
        .unwrap();
    }
    assert_eq!(remove_report.chunks, 0);
    flush_chunk(
        peer,
        &mut remove_baseline,
        &mut remove_pending,
        &remove_bridge,
        &mut remove_report,
        &catalog,
    )
    .unwrap();
    let (_, ReplicationMessage::Snapshot(remove_batch)) = take_message(&remove_bridge) else {
        panic!("expected atomic removal batch")
    };
    assert_eq!(remove_batch.removed_scripts(), &[remove_prerequisite, remove_dependent]);
}

pub(super) fn removal_baseline(count: usize) -> (PeerBaseline, Vec<NetworkScriptKey>) {
    let keys = (1..=count)
        .map(|id| NetworkScriptKey::new(NetworkEntityId::new(id as u64).unwrap(), 1).unwrap())
        .collect::<Vec<_>>();
    let baseline = PeerBaseline {
        owners: BTreeMap::new(),
        initialized: true,
        fully_emitted_membership_revision: None,
        fully_emitted_interest_source: None,
        known_entities: keys.iter().map(|key| key.entity()).collect(),
        scripts: keys
            .iter()
            .copied()
            .map(|key| (key, SentScript::new(1, 1, None)))
            .collect(),
        acknowledging: BTreeSet::new(),
        script_scan_cursor: None,
        next_sequence: Some(NonZeroU64::MIN),
        last_retained_sequence: None,
        last_acknowledged_sequence: None,
    };
    (baseline, keys)
}

fn current_scripts(dependencies: BTreeMap<u64, Vec<u64>>, keys: &[NetworkScriptKey]) -> CurrentScripts {
    let mut current = CurrentScripts::new(dependencies).unwrap();
    for key in keys {
        let runtime = RuntimeScriptStorage {
            entity: Entity::new(key.entity().value() as u32, 1),
            attachment_identity: 1,
            insertion: 1,
        };
        current.scripts.insert(*key, runtime);
    }
    current
}

#[test]
fn membership_revision_advances_only_on_exact_change_and_checks_exhaustion() {
    let mut fixture = fixture_with_count(2);
    let bridge = bridge_with(&[]);
    let mut server = ServerReplication::new();
    let emit = |server: &mut ServerReplication, fixture: &mut Fixture| {
        let emission = server.emit(
            &mut fixture.world,
            &fixture.catalog,
            &[],
            &bridge,
            &ScriptMutationBatch::default(),
        );
        (emission.err(), server.membership.map(NonZeroU64::get))
    };
    assert_eq!(emit(&mut server, &mut fixture), (None, Some(1)));
    assert_eq!(server.last_emit_work.membership_changes, 1);
    assert_eq!(emit(&mut server, &mut fixture), (None, Some(1)));
    assert_eq!(server.last_emit_work.membership_changes, 0);

    server.membership = NonZeroU64::new(u64::MAX);
    assert_eq!(emit(&mut server, &mut fixture), (None, Some(u64::MAX)));
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entities[1], ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID))
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            emit(&mut server, &mut fixture),
            (
                Some(ServerReplicationError::MembershipRevisionExhausted),
                Some(u64::MAX)
            )
        );
    }
}

#[test]
fn aggregate_baseline_errors_identify_only_the_offending_peer() {
    let peer = ConnectionId(19);
    let mut server = ServerReplication::new();
    let baseline = PeerBaseline::default();
    server.retained_entities = MAX_REPLICATION_SERVER_RETAINED_ENTITIES;
    assert_eq!(
        server.preflight_peer_baseline(peer, &baseline, 1, 0),
        Err(ServerReplicationError::AggregatePeerEntityBaselineLimit {
            peer,
            projected: MAX_REPLICATION_SERVER_RETAINED_ENTITIES + 1,
            limit: MAX_REPLICATION_SERVER_RETAINED_ENTITIES,
        })
    );

    server.retained_entities = 0;
    server.retained_scripts = MAX_REPLICATION_SERVER_RETAINED_SCRIPTS;
    assert_eq!(
        server.preflight_peer_baseline(peer, &baseline, 0, 1),
        Err(ServerReplicationError::AggregatePeerScriptBaselineLimit {
            peer,
            projected: MAX_REPLICATION_SERVER_RETAINED_SCRIPTS + 1,
            limit: MAX_REPLICATION_SERVER_RETAINED_SCRIPTS,
        })
    );
}

#[test]
fn live_required_storage_validation_follows_nonreplicated_transitive_requirements() {
    const ROOT: u64 = 0x1001;
    const HELPER: u64 = 0x1002;
    const LEAF: u64 = 0x1003;

    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId::from_raw_unchecked(ROOT),
        "Game.Root".to_owned(),
        1,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId::from_raw_unchecked(HELPER),
        "Game.Helper".to_owned(),
        2,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId::from_raw_unchecked(LEAF),
        "Game.Leaf".to_owned(),
        3,
        CallbackMask::NONE,
    );
    script_types.set_required_components(
        ScriptTypeId::from_raw_unchecked(ROOT),
        vec![ScriptTypeId::from_raw_unchecked(HELPER)],
    );
    script_types.set_required_components(
        ScriptTypeId::from_raw_unchecked(HELPER),
        vec![ScriptTypeId::from_raw_unchecked(LEAF)],
    );

    let mut world = World::new();
    world.insert_resource(ManagedScriptStore::new());
    let entity = world.spawn();
    let root = ScriptSlot::new(GCHandle(1), entity_bits(entity), CallbackMask::NONE);
    let helper = ScriptSlot::new(GCHandle(2), entity_bits(entity), CallbackMask::NONE);
    let mut scripts = world.resource_mut::<ManagedScriptStore>();
    scripts
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(ROOT),
            ManagedScriptEntry::new(root, Vec::new()),
            0,
        )
        .unwrap();
    scripts
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(HELPER),
            ManagedScriptEntry::new(helper, Vec::new()),
            0,
        )
        .unwrap();

    let attached = RuntimeScriptStorage {
        entity,
        attachment_identity: 1,
        insertion: 1,
    };
    assert_eq!(
        validate_live_required_script_storage(
            &script_types,
            &world.resource::<ManagedScriptStore>(),
            &[(ROOT, attached)],
        ),
        Err(ServerReplicationError::MissingLiveRequiredScript {
            entity,
            script_type_id: ROOT,
            required_type_id: LEAF,
        })
    );
}

pub(super) fn chunk_catalog(count: usize) -> ScriptReplicationCatalog {
    let entries = (1..=count)
        .map(|id| {
            let mut entry = field_entry();
            entry.type_id = id as u64;
            entry
        })
        .collect::<Vec<_>>();
    let mut types = ScriptTypeMap::new();
    for entry in &entries {
        types.register(
            ScriptTypeId::from_raw_unchecked(entry.type_id),
            format!("Game.Type{}", entry.type_id),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
    }
    discover_script_replication_catalog(&FieldMapResource::from_entries(entries), &types).unwrap()
}

fn chunk_snapshot(catalog: &ScriptReplicationCatalog, key: NetworkScriptKey) -> Vec<u8> {
    let snapshot = crate::replication::script::extract_script_snapshot(
        catalog,
        key.entity(),
        key.script_type_id(),
        Some(&[0; 4]),
        None,
        None,
    )
    .unwrap();
    crate::replication::script::encode_script_snapshot(catalog, &snapshot).unwrap()
}
