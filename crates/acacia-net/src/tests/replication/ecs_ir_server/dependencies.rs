use super::*;

#[test]
fn aggregate_budget_projection_has_exact_boundary_and_replacement_semantics() {
    assert_eq!(
        projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_ENTITIES, 1, 1,),
        Ok(MAX_ECS_IR_SERVER_RETAINED_ENTITIES)
    );
    assert_eq!(
        projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_ENTITIES, 0, 1,),
        Ok(MAX_ECS_IR_SERVER_RETAINED_ENTITIES + 1)
    );
    assert_eq!(
        projected_replacement_count(MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS, 7, 3,),
        Ok(MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS - 4)
    );
}

#[test]
fn removing_peer_releases_aggregate_baseline_budget_for_reuse() {
    let mut fixture = fixture();
    let first = ConnectionId(7);
    let second = ConnectionId(8);
    let bridge = bridge_with(&[first, second]);
    let mut server = EcsIrServerReplication::new();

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
    assert_eq!(server.retained_script_fingerprints, 1);

    assert!(server.remove_peer(first));
    assert_eq!(server.retained_entities, 0);
    assert_eq!(server.retained_script_fingerprints, 0);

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
    assert_eq!(server.retained_script_fingerprints, 1);
    assert_retained_counts(&server);
}

#[test]
fn stale_cursor_cannot_rotate_new_dependencies_behind_known_updates() {
    let entity = NetworkEntityId::new(1).unwrap();
    let dependent = EcsIrScriptKey::new(entity, 1).unwrap();
    let prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
    let known_update = EcsIrScriptKey::new(entity, 3).unwrap();
    let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new()), (3, Vec::new())]);
    let order = order_script_keys(
        BTreeSet::from([dependent, prerequisite, known_update]),
        &dependencies,
        ScriptDependencyDirection::PrerequisitesFirst,
    )
    .unwrap();
    let baseline = PeerBaseline {
        owners: BTreeMap::new(),
        script_fingerprints: BTreeMap::from([(
            known_update,
            ScriptSnapshotFingerprint {
                input_ack: None,
                digest: 3,
                encoded_len: 1,
            },
        )]),
        script_scan_cursor: Some(dependent),
        ..PeerBaseline::default()
    };
    let membership = ServerMembershipCache {
        node_groups: BTreeMap::new(),
        revision: Some(NonZeroU64::MIN),
        entities: BTreeSet::from([entity]),
        snapshot_ranks: order
            .iter()
            .copied()
            .enumerate()
            .map(|(rank, key)| (key, rank))
            .collect(),
        snapshot_order: order,
    };

    assert_eq!(
        order_peer_snapshot_candidates(
            &membership,
            &BTreeSet::from([dependent, prerequisite, known_update]),
            &baseline,
        ),
        vec![prerequisite, dependent, known_update]
    );
}

#[test]
fn byte_boundary_splits_transitive_replicated_prerequisite_before_inverse_id_dependent() {
    let catalog = chunk_catalog(2);
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let entity = NetworkEntityId::new(1).unwrap();
    let dependent = EcsIrScriptKey::new(entity, 1).unwrap();
    let prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
    let dependencies = BTreeMap::from([(1, vec![2]), (2, Vec::new())]);
    let order = order_script_keys(
        BTreeSet::from([dependent, prerequisite]),
        &dependencies,
        ScriptDependencyDirection::PrerequisitesFirst,
    )
    .unwrap();
    assert_eq!(order, vec![prerequisite, dependent]);

    let mut baseline = PeerBaseline::default();
    let time = crate::replication::EcsIrSnapshotTime {
        tick: u64::MAX,
        elapsed_nanos: 123_456_789,
    };
    let mut pending = PendingChunk::new(time);
    pending.encoded_bytes =
        MAX_APPLICATION_PAYLOAD_BYTES - 4 - chunk_snapshot(&catalog, prerequisite).len();
    let mut report = PeerEmission {
        chunks: 0,
        bytes: 0,
    };
    for key in order {
        let bytes = chunk_snapshot(&catalog, key);
        push_change(
            Change::Script(
                key,
                ScriptSnapshotFingerprint::from_encoded(&bytes),
                bytes,
                None,
            ),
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
    assert_eq!(
        baseline
            .script_fingerprints
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![prerequisite]
    );
    let (_, EcsIrMessage::Snapshot(first)) = take_message(&bridge) else {
        panic!("expected prerequisite snapshot")
    };
    assert_eq!(snapshot_keys(&first), [prerequisite]);
    assert_eq!(first.time(), time);

    flush_chunk(
        peer,
        &mut baseline,
        &mut pending,
        &bridge,
        &mut report,
        &catalog,
    )
    .unwrap();
    let (_, EcsIrMessage::Snapshot(second)) = take_message(&bridge) else {
        panic!("expected dependent snapshot")
    };
    assert_eq!(snapshot_keys(&second), [dependent]);
    assert_eq!(second.time(), time);
    assert_eq!(second.sequence(), NonZeroU64::new(2).unwrap());
}

#[test]
fn byte_boundary_splits_inverse_id_dependent_removal_before_transitive_prerequisite() {
    let catalog = chunk_catalog(2);
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let entity = NetworkEntityId::new(1).unwrap();
    let prerequisite = EcsIrScriptKey::new(entity, 1).unwrap();
    let dependent = EcsIrScriptKey::new(entity, 2).unwrap();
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
        script_fingerprints: BTreeMap::from([
            (
                prerequisite,
                ScriptSnapshotFingerprint {
                    input_ack: None,
                    digest: 1,
                    encoded_len: 1,
                },
            ),
            (
                dependent,
                ScriptSnapshotFingerprint {
                    input_ack: None,
                    digest: 2,
                    encoded_len: 1,
                },
            ),
        ]),
        ..PeerBaseline::default()
    };
    let mut pending = PendingChunk::new(Default::default());
    pending.encoded_bytes = MAX_APPLICATION_PAYLOAD_BYTES - 16;
    let mut report = PeerEmission {
        chunks: 0,
        bytes: 0,
    };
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
    assert_eq!(
        baseline
            .script_fingerprints
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![prerequisite]
    );
    let (_, EcsIrMessage::Snapshot(first)) = take_message(&bridge) else {
        panic!("expected dependent removal")
    };
    assert_eq!(first.removed_scripts(), &[dependent]);

    flush_chunk(
        peer,
        &mut baseline,
        &mut pending,
        &bridge,
        &mut report,
        &catalog,
    )
    .unwrap();
    let (_, EcsIrMessage::Snapshot(second)) = take_message(&bridge) else {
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
    let add_dependent = EcsIrScriptKey::new(entity, 1).unwrap();
    let add_prerequisite = EcsIrScriptKey::new(entity, 2).unwrap();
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
    let mut add_report = PeerEmission {
        chunks: 0,
        bytes: 0,
    };
    for key in add_order {
        let bytes = chunk_snapshot(&catalog, key);
        push_change(
            Change::Script(
                key,
                ScriptSnapshotFingerprint::from_encoded(&bytes),
                bytes,
                None,
            ),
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
    let (_, EcsIrMessage::Snapshot(add_batch)) = take_message(&add_bridge) else {
        panic!("expected atomic addition batch")
    };
    assert_eq!(snapshot_keys(&add_batch), [add_dependent, add_prerequisite]);

    let remove_prerequisite = EcsIrScriptKey::new(entity, 1).unwrap();
    let remove_dependent = EcsIrScriptKey::new(entity, 2).unwrap();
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
        script_fingerprints: BTreeMap::from([
            (
                remove_prerequisite,
                ScriptSnapshotFingerprint {
                    input_ack: None,
                    digest: 1,
                    encoded_len: 1,
                },
            ),
            (
                remove_dependent,
                ScriptSnapshotFingerprint {
                    input_ack: None,
                    digest: 2,
                    encoded_len: 1,
                },
            ),
        ]),
        ..PeerBaseline::default()
    };
    let mut remove_pending = PendingChunk::new(Default::default());
    let mut remove_report = PeerEmission {
        chunks: 0,
        bytes: 0,
    };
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
    let (_, EcsIrMessage::Snapshot(remove_batch)) = take_message(&remove_bridge) else {
        panic!("expected atomic removal batch")
    };
    assert_eq!(
        remove_batch.removed_scripts(),
        &[remove_prerequisite, remove_dependent]
    );
}

pub(super) fn removal_baseline(count: usize) -> (PeerBaseline, Vec<EcsIrScriptKey>) {
    let keys = (1..=count)
        .map(|id| EcsIrScriptKey::new(NetworkEntityId::new(id as u64).unwrap(), 1).unwrap())
        .collect::<Vec<_>>();
    let baseline = PeerBaseline {
        owners: BTreeMap::new(),
        initialized: true,
        fully_emitted_membership_revision: None,
        fully_emitted_interest_source: None,
        known_entities: keys.iter().map(|key| key.entity()).collect(),
        script_fingerprints: keys
            .iter()
            .copied()
            .map(|key| {
                (
                    key,
                    ScriptSnapshotFingerprint {
                        input_ack: None,
                        digest: key.script_type_id() as u128,
                        encoded_len: 1,
                    },
                )
            })
            .collect(),
        script_scan_cursor: None,
        next_sequence: Some(NonZeroU64::MIN),
        last_retained_sequence: None,
        last_acknowledged_sequence: None,
    };
    (baseline, keys)
}

fn empty_current_scripts() -> CurrentScripts {
    CurrentScripts {
        node_groups: BTreeMap::new(),
        group_roots: BTreeMap::new(),
        owners: BTreeMap::new(),
        scripts: BTreeMap::new(),
        dependencies: BTreeMap::new(),
        local_keys: HashMap::new(),
        entity_scripts: HashMap::new(),
        #[cfg(feature = "interest")]
        network_entities: HashMap::new(),
        local_entities: BTreeMap::new(),
        entities: BTreeSet::new(),
    }
}

#[test]
fn membership_revision_advances_only_on_exact_change_and_checks_exhaustion() {
    let mut membership = ServerMembershipCache::default();
    let mut current = empty_current_scripts();
    let mut work = ServerEmitWork::default();
    let initial = membership.reconcile(&current, &mut work).unwrap();
    assert_eq!(initial, NonZeroU64::MIN);
    assert_eq!(work.membership_rebuilds, 1);

    let mut unchanged_work = ServerEmitWork::default();
    assert_eq!(
        membership.reconcile(&current, &mut unchanged_work),
        Ok(initial)
    );
    assert_eq!(unchanged_work.membership_rebuilds, 0);

    membership.revision = NonZeroU64::new(u64::MAX);
    current.entities.insert(NetworkEntityId::new(1).unwrap());
    assert_eq!(
        membership.reconcile(&current, &mut ServerEmitWork::default()),
        Err(EcsIrServerError::MembershipRevisionExhausted)
    );
    assert_eq!(membership.revision, NonZeroU64::new(u64::MAX));
    assert!(membership.entities.is_empty());
    assert!(membership.snapshot_order.is_empty());
    assert!(membership.snapshot_ranks.is_empty());
}

#[test]
fn aggregate_baseline_errors_identify_only_the_offending_peer() {
    let peer = ConnectionId(19);
    let mut server = EcsIrServerReplication::new();
    let baseline = PeerBaseline::default();
    let mut current = empty_current_scripts();
    current.entities.insert(NetworkEntityId::new(1).unwrap());
    server.retained_entities = MAX_ECS_IR_SERVER_RETAINED_ENTITIES;
    assert_eq!(
        server.preflight_peer_baseline(peer, &baseline, current.entities.len(), 0),
        Err(EcsIrServerError::AggregatePeerEntityBaselineLimit {
            peer,
            projected: MAX_ECS_IR_SERVER_RETAINED_ENTITIES + 1,
            limit: MAX_ECS_IR_SERVER_RETAINED_ENTITIES,
        })
    );

    server.retained_entities = 0;
    server.retained_script_fingerprints = MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS;
    current.entities.clear();
    current.scripts.insert(
        EcsIrScriptKey::new(NetworkEntityId::new(1).unwrap(), 1).unwrap(),
        RuntimeScriptStorage {
            entity: Entity::new(1, 0),
            attachment_identity: 1,
        },
    );
    assert_eq!(
        server.preflight_peer_baseline(peer, &baseline, 0, current.scripts.len()),
        Err(EcsIrServerError::AggregatePeerScriptBaselineLimit {
            peer,
            projected: MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS + 1,
            limit: MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS,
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
        ScriptTypeId(ROOT),
        "Game.Root".to_owned(),
        1,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId(HELPER),
        "Game.Helper".to_owned(),
        2,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId(LEAF),
        "Game.Leaf".to_owned(),
        3,
        CallbackMask::NONE,
    );
    script_types.set_required_components(ScriptTypeId(ROOT), vec![ScriptTypeId(HELPER)]);
    script_types.set_required_components(ScriptTypeId(HELPER), vec![ScriptTypeId(LEAF)]);

    let mut world = World::new();
    world.insert_resource(ManagedScriptStore::new());
    let entity = world.spawn();
    let root = ScriptSlot::new(GCHandle(1), entity_bits(entity), CallbackMask::NONE);
    let helper = ScriptSlot::new(GCHandle(2), entity_bits(entity), CallbackMask::NONE);
    let scripts = world.resource_mut::<ManagedScriptStore>();
    scripts
        .insert(
            entity,
            ScriptTypeId(ROOT),
            ManagedScriptEntry::new(root, Vec::new()),
            0,
        )
        .unwrap();
    scripts
        .insert(
            entity,
            ScriptTypeId(HELPER),
            ManagedScriptEntry::new(helper, Vec::new()),
            0,
        )
        .unwrap();

    assert_eq!(
        validate_live_required_script_storage(
            &script_types,
            &world.resource::<ManagedScriptStore>(),
            &[(entity, ROOT, 1)],
        ),
        Err(EcsIrServerError::MissingLiveRequiredScript {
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
            ScriptTypeId(entry.type_id),
            format!("Game.Type{}", entry.type_id),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
    }
    discover_script_replication_catalog(&FieldMapResource::from_entries(entries), &types).unwrap()
}

fn chunk_snapshot(catalog: &ScriptReplicationCatalog, key: EcsIrScriptKey) -> Vec<u8> {
    let snapshot = crate::replication::script::extract_script_snapshot(
        catalog,
        key.entity(),
        key.script_type_id(),
        Some(&[0; 4]),
        None,
        None,
    )
    .unwrap();
    crate::replication::script::encode_script_snapshot(&snapshot).unwrap()
}
