use super::*;

#[test]
fn initial_state_is_retained_before_baseline_and_ack_progress() {
    let mut fixture = fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();

    let report = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(report.journal_covered());
    assert_eq!(report.ready_peers(), &[peer]);
    assert_eq!(report.retained_chunks(), 1);
    assert!(report.retained_bytes() > 0);
    assert_eq!(server.last_retained_sequence(peer), NonZeroU64::new(1));

    let (emitted_peer, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
        panic!("expected snapshot")
    };
    assert_eq!(emitted_peer, peer);
    assert_eq!(batch.sequence(), NonZeroU64::MIN);
    assert_eq!(batch.spawns().len(), 1);
    assert_eq!(batch.scripts().len(), 1);
    let script = decode_script_snapshot(&batch.scripts()[0]).unwrap();
    assert_eq!(script.script_type_id(), SCRIPT_TYPE_ID);
    assert_eq!(script.entity(), batch.spawns()[0]);
    assert_eq!(script.fields()[0].bytes(), &120i32.to_le_bytes());

    assert!(server.acknowledge(peer, NonZeroU64::MIN).unwrap());
    assert!(!server.acknowledge(peer, NonZeroU64::MIN).unwrap());
    assert_eq!(
        server.acknowledge(peer, NonZeroU64::new(2).unwrap()),
        Err(EcsIrServerError::AckBeyondRetained {
            peer,
            retained: NonZeroU64::MIN,
            received: NonZeroU64::new(2).unwrap(),
        })
    );
}

#[test]
fn journal_and_reference_owner_mutations_emit_full_selected_script_snapshots() {
    let mut fixture = fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    take_message(&bridge);

    let script_owner = script_owner(&fixture, fixture.entity);
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: Vec::new(),
        fields: vec![ScriptFieldMutation {
            owner: script_owner,
            field_id: 1,
        }],
    };
    let unchanged = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &mutations,
        )
        .unwrap();
    assert!(unchanged.journal_covered());
    assert_eq!(unchanged.retained_chunks(), 0);
    assert_eq!(bridge.next_outbound_len().unwrap(), None);

    set_health(&mut fixture, 121);
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &mutations,
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
        panic!("expected script mutation snapshot")
    };
    assert!(batch.spawns().is_empty());
    assert_eq!(batch.scripts().len(), 1);

    let reference_owner =
        OwnerKey::reference(entity_bits(fixture.entity), 99, 100, 101, 1).unwrap();
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: vec![reference_owner],
        fields: Vec::new(),
    };
    set_health(&mut fixture, 122);
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &mutations,
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
        panic!("expected reference-owner snapshot")
    };
    assert_eq!(batch.scripts().len(), 1);
}

#[test]
fn stale_attachment_mutations_do_not_dirty_replacement_storage() {
    let mut fixture = fixture();
    let stale_owner = script_owner(&fixture, fixture.entity);
    let replacement_slot = ScriptSlot::new(
        GCHandle(99),
        entity_bits(fixture.entity),
        CallbackMask::NONE,
    );
    let scripts = fixture.world.resource_mut::<ManagedScriptStore>();
    scripts
        .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap();
    scripts
        .insert(
            fixture.entity,
            ScriptTypeId(SCRIPT_TYPE_ID),
            ManagedScriptEntry::new(replacement_slot, 321i32.to_le_bytes().to_vec()),
            std::mem::size_of::<i32>(),
        )
        .unwrap();

    let current = collect_current_scripts(&mut fixture.world, &fixture.catalog).unwrap();
    let stale = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: vec![stale_owner],
        fields: Vec::new(),
    };
    assert!(
        collect_dirty_scripts(&stale, &fixture.catalog, &current)
            .unwrap()
            .is_empty()
    );

    let live = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: vec![script_owner(&fixture, fixture.entity)],
        fields: Vec::new(),
    };
    assert_eq!(
        collect_dirty_scripts(&live, &fixture.catalog, &current)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn omitted_schema_peer_loses_baseline_and_receives_full_state_when_ready_again() {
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

    let empty = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(empty.journal_covered());
    assert_eq!(server.peer_count(), 0);
    assert_eq!(server.retained_entities, 0);
    assert_eq!(server.retained_script_fingerprints, 0);

    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[first, second],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let (peer_a, EcsIrMessage::Snapshot(batch_a)) = take_message(&bridge) else {
        panic!("expected first full state")
    };
    let (peer_b, EcsIrMessage::Snapshot(batch_b)) = take_message(&bridge) else {
        panic!("expected second full state")
    };
    let mut emitted_peers = [peer_a, peer_b];
    emitted_peers.sort_unstable_by_key(|peer| peer.0);
    assert_eq!(emitted_peers, [first, second]);
    assert_eq!(batch_a.spawns().len(), 1);
    assert_eq!(batch_b.spawns().len(), 1);
}

#[test]
fn removing_the_last_replicated_script_emits_only_a_stable_identity_despawn() {
    let mut fixture = fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(initial)) = take_message(&bridge) else {
        panic!("expected initial state")
    };
    let identity = initial.spawns()[0];
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap();

    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(batch)) = take_message(&bridge) else {
        panic!("expected despawn")
    };
    assert_eq!(batch.despawns(), &[identity]);
    assert!(batch.removed_scripts().is_empty());
    assert!(batch.scripts().is_empty());
}

#[test]
fn unchanged_membership_is_compared_once_and_many_peers_take_constant_work() {
    let script_count = 64;
    let mut fixture = fixture_with_count(script_count);
    let peers = (7..15).map(ConnectionId).collect::<Vec<_>>();
    let bridge = bridge_with(&peers);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    drain_snapshot_batches(&bridge);

    let unchanged = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();

    assert_eq!(unchanged.retained_chunks(), 0);
    assert_eq!(server.last_emit_work.membership_rebuilds, 0);
    assert_eq!(
        server.last_emit_work.membership_entity_keys_compared,
        script_count
    );
    assert_eq!(
        server.last_emit_work.membership_script_keys_compared,
        script_count
    );
    assert_eq!(server.last_emit_work.fast_path_peers, peers.len());
    assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
    assert_eq!(server.last_emit_work.peer_snapshot_candidates_walked, 0);
    assert_eq!(server.last_emit_work.snapshot_materializations, 0);
    assert_eq!(bridge.next_outbound_len().unwrap(), None);
}

#[test]
fn dirty_subset_uses_cached_ranks_without_per_peer_full_order_scans() {
    let script_count = 128;
    let mut fixture = fixture_with_count(script_count);
    let peers = (7..11).map(ConnectionId).collect::<Vec<_>>();
    let bridge = bridge_with(&peers);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    drain_snapshot_batches(&bridge);

    let dirty_entity = fixture.entities[17];
    set_entity_health(&mut fixture, dirty_entity, 77_777);
    let dirty = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: vec![script_owner(&fixture, dirty_entity)],
        fields: Vec::new(),
    };
    let report = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &dirty,
        )
        .unwrap();

    assert_eq!(report.retained_chunks(), peers.len());
    assert_eq!(
        server.last_emit_work.membership_script_keys_compared,
        script_count
    );
    assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
    assert_eq!(
        server.last_emit_work.peer_snapshot_candidates_walked,
        peers.len()
    );
    assert_eq!(server.last_emit_work.snapshot_materializations, 1);
    let batches = drain_snapshot_batches(&bridge);
    assert_eq!(batches.len(), peers.len());
    assert!(
        batches
            .iter()
            .all(|(_, batch)| snapshot_keys(batch).len() == 1)
    );
}

#[test]
fn unchanged_new_peer_and_membership_change_reconcile_exactly() {
    let mut fixture = fixture_with_count(2);
    let first = ConnectionId(7);
    let second = ConnectionId(8);
    let peers = [first, second];
    let bridge = bridge_with(&peers);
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

    let joined = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(joined.retained_chunks(), 1);
    assert_eq!(server.last_emit_work.membership_rebuilds, 0);
    assert_eq!(server.last_emit_work.fast_path_peers, 1);
    assert!(server.last_emit_work.peer_membership_keys_walked > 0);
    let (joined_peer, EcsIrMessage::Snapshot(joined_batch)) = take_message(&bridge) else {
        panic!("expected new peer full reconciliation")
    };
    assert_eq!(joined_peer, second);
    assert_eq!(joined_batch.spawns().len(), 2);
    assert_eq!(joined_batch.scripts().len(), 2);

    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entities[1], ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap();
    let changed = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(changed.retained_chunks(), peers.len());
    assert_eq!(server.last_emit_work.membership_rebuilds, 1);
    assert_eq!(server.last_emit_work.fast_path_peers, 0);
    let batches = drain_snapshot_batches(&bridge);
    assert_eq!(batches.len(), peers.len());
    assert!(batches.iter().all(|(_, batch)| batch.despawns().len() == 1));
    for peer in peers {
        assert_eq!(
            server.peers[&peer].fully_emitted_membership_revision,
            server.membership.revision
        );
    }
}

#[test]
fn saturated_initial_and_dirty_scans_reach_every_suffix_for_every_peer() {
    let script_count = MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1;
    let mut fixture = fixture_with_count(script_count);
    let peers = [ConnectionId(7), ConnectionId(8)];
    let filler_peers = (100..116).map(ConnectionId).collect::<Vec<_>>();
    let connected_peers = peers
        .iter()
        .chain(&filler_peers)
        .copied()
        .collect::<Vec<_>>();
    let bridge = bridge_with(&connected_peers);
    let mut server = EcsIrServerReplication::new();

    let (initial_seen, initial_order) = run_saturated_phase(
        &mut fixture,
        &mut server,
        &bridge,
        &peers,
        &filler_peers,
        &ScriptMutationBatch::default(),
        false,
    );
    assert!(initial_order.len() >= 2);
    assert_ne!(initial_order[0], initial_order[1]);
    for peer in peers {
        let seen = &initial_seen[&peer];
        assert_eq!(seen.len(), script_count);
        assert!(seen.values().all(|count| *count == 1));
        assert_eq!(
            server.peers[&peer].fully_emitted_membership_revision,
            server.membership.revision
        );
    }

    let entities = fixture.entities.clone();
    for (index, entity) in entities.iter().copied().enumerate() {
        set_entity_health(
            &mut fixture,
            entity,
            i32::try_from(index).unwrap() + 100_000,
        );
    }
    let dirty = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: entities
            .iter()
            .map(|entity| script_owner(&fixture, *entity))
            .collect(),
        fields: Vec::new(),
    };
    let (dirty_seen, dirty_order) = run_saturated_phase(
        &mut fixture,
        &mut server,
        &bridge,
        &peers,
        &filler_peers,
        &dirty,
        true,
    );
    assert!(dirty_order.len() >= 2);
    assert_ne!(dirty_order[0], dirty_order[1]);
    for peer in peers {
        let seen = &dirty_seen[&peer];
        assert_eq!(seen.len(), script_count);
        let highest = *seen.keys().max().unwrap();
        assert!(seen[&highest] >= 1);
        assert!(seen.values().all(|count| *count >= 1));
        assert_eq!(
            server.peers[&peer].fully_emitted_membership_revision,
            server.membership.revision
        );
    }

    let unchanged_full_resync = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &peers,
            &bridge,
            &ScriptMutationBatch {
                full_resync_required: true,
                owner_resyncs: Vec::new(),
                fields: Vec::new(),
            },
        )
        .unwrap();
    assert!(unchanged_full_resync.journal_covered());
    assert_eq!(unchanged_full_resync.retained_chunks(), 0);
    assert_eq!(bridge.next_outbound_len().unwrap(), None);
}

#[test]
fn reference_identities_reuse_across_scripts_and_reset_for_owner_or_despawn() {
    let network_entity = NetworkEntityId::new(1).unwrap();
    let reference_schema = FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
    let first_table = ScriptReferenceTable::new(reference_schema.clone());
    let replacement_table = ScriptReferenceTable::new(reference_schema);
    let source = ReferenceId::new(11).unwrap();
    let other_source = ReferenceId::new(12).unwrap();
    let mut identities = ServerReferenceIdentities::default();

    let first = identities
        .network_id_for(network_entity, first_table.owner(), source)
        .unwrap();
    let reused_by_another_script = identities
        .network_id_for(network_entity, first_table.owner(), source)
        .unwrap();
    let other = identities
        .network_id_for(network_entity, first_table.owner(), other_source)
        .unwrap();
    assert_eq!(reused_by_another_script, first);
    assert_ne!(other, first);
    assert_eq!(identities.total_assignments, 2);

    let after_owner_replacement = identities
        .network_id_for(network_entity, replacement_table.owner(), source)
        .unwrap();
    assert_ne!(after_owner_replacement, first);
    let state = &identities.entities[&network_entity];
    assert_eq!(state.assignments.len(), 1);
    assert_eq!(identities.total_assignments, 1);
    assert!(
        state
            .assignments
            .contains_key(&(replacement_table.owner(), source))
    );

    identities.retain_entities(&BTreeSet::new());
    assert!(identities.entities.is_empty());
    assert_eq!(identities.total_assignments, 0);
}

#[test]
fn reference_identity_state_enforces_the_per_entity_bound() {
    let network_entity = NetworkEntityId::new(1).unwrap();
    let reference_schema = FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
    let table = ScriptReferenceTable::new(reference_schema);
    let mut identities = ServerReferenceIdentities::default();
    for raw in 1..=MAX_NETWORK_REFERENCES_PER_ENTITY {
        identities
            .network_id_for(
                network_entity,
                table.owner(),
                ReferenceId::new(u64::try_from(raw).unwrap()).unwrap(),
            )
            .unwrap();
    }
    assert_eq!(
        identities.network_id_for(
            network_entity,
            table.owner(),
            ReferenceId::new(u64::try_from(MAX_NETWORK_REFERENCES_PER_ENTITY).unwrap() + 1,)
                .unwrap(),
        ),
        Err(EcsIrServerError::ReferenceIdentityCapacity {
            entity: network_entity,
            limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
        })
    );
}

#[test]
fn reference_identity_allocator_reports_exhaustion_without_panicking() {
    let network_entity = NetworkEntityId::new(1).unwrap();
    let reference_schema = FieldMapResource::from_entries(vec![field_entry()]).reference_schema();
    let table = ScriptReferenceTable::new(reference_schema);
    let mut identities = ServerReferenceIdentities::default();
    identities
        .entities
        .entry(network_entity)
        .or_default()
        .next_network_id = NonZeroU64::new(MAX_NETWORK_REFERENCE_ID);

    assert_eq!(
        identities
            .network_id_for(network_entity, table.owner(), ReferenceId::new(1).unwrap(),)
            .unwrap()
            .get(),
        MAX_NETWORK_REFERENCE_ID
    );
    assert_eq!(
        identities.network_id_for(network_entity, table.owner(), ReferenceId::new(2).unwrap(),),
        Err(EcsIrServerError::ReferenceIdentityExhausted {
            entity: network_entity,
        })
    );
}
