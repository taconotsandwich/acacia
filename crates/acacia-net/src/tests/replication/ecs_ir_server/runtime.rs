use super::dependencies::removal_baseline;
use super::*;

#[cfg(feature = "interest")]
#[test]
fn interest_leave_and_reentry_despawn_then_full_spawn_with_stable_identity() {
    let mut fixture = fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();
    fixture
        .world
        .resource_mut::<NetworkEntityRegistry>()
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [fixture.entity])
        .unwrap();
    let stable_id = fixture
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(fixture.entity)
        .unwrap();

    let mut tracker = InterestTracker::new(InterestConfig::new(10.0));
    tracker.add_client(peer);
    tracker.track_entity(fixture.entity, Vec3::ZERO);
    tracker.set_view_origin(peer, Vec3::ZERO);
    tracker.tick(&World::new());
    fixture.world.insert_resource(tracker);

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
        panic!("expected initial interest snapshot")
    };
    assert_eq!(initial.spawns(), &[stable_id]);
    assert_eq!(initial.scripts().len(), 1);

    let mut tracker = fixture.world.remove_resource::<InterestTracker>().unwrap();
    tracker.update_position(fixture.entity, Vec3::new(100.0, 0.0, 0.0));
    tracker.tick(&World::new());
    fixture.world.insert_resource(tracker);
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(left)) = take_message(&bridge) else {
        panic!("expected interest-leave snapshot")
    };
    assert_eq!(left.despawns(), &[stable_id]);
    assert!(left.removed_scripts().is_empty());
    assert!(left.scripts().is_empty());
    let registry = fixture.world.resource::<NetworkEntityRegistry>();
    assert_eq!(registry.id_for(fixture.entity), Some(stable_id));
    assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, fixture.entity));
    assert!(registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity));
    drop(registry);

    let mut tracker = fixture.world.remove_resource::<InterestTracker>().unwrap();
    tracker.update_position(fixture.entity, Vec3::ZERO);
    tracker.tick(&World::new());
    fixture.world.insert_resource(tracker);
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let (_, EcsIrMessage::Snapshot(reentered)) = take_message(&bridge) else {
        panic!("expected interest-reentry snapshot")
    };
    assert_eq!(reentered.spawns(), &[stable_id]);
    assert_eq!(reentered.scripts().len(), 1);

    let unchanged = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(unchanged.retained_chunks(), 0);
    assert_eq!(server.last_emit_work.fast_path_peers, 1);
    assert_eq!(server.last_emit_work.peer_membership_keys_walked, 0);
    assert_eq!(server.last_emit_work.peer_snapshot_candidates_walked, 0);
}

#[cfg(feature = "interest")]
#[test]
fn interest_tracker_replacement_cannot_reuse_a_stale_membership_revision() {
    let mut fixture = fixture();
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    let mut server = EcsIrServerReplication::new();

    let mut first = InterestTracker::new(InterestConfig::new(10.0));
    first.add_client(peer);
    first.track_entity(fixture.entity, Vec3::ZERO);
    first.set_view_origin(peer, Vec3::ZERO);
    first.tick(&World::new());
    let first_revision = first.client_revision(peer);
    fixture.world.insert_resource(first);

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
        panic!("expected initial interest snapshot")
    };
    assert_eq!(initial.scripts().len(), 1);

    let unrelated = fixture.world.spawn();
    let mut replacement = InterestTracker::new(InterestConfig::new(10.0));
    replacement.add_client(peer);
    replacement.track_entity(unrelated, Vec3::ZERO);
    replacement.set_view_origin(peer, Vec3::ZERO);
    replacement.tick(&World::new());
    assert_eq!(replacement.client_revision(peer), first_revision);
    fixture.world.insert_resource(replacement);

    let emission = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();

    assert_eq!(emission.retained_chunks(), 1);
    let (_, EcsIrMessage::Snapshot(reconciled)) = take_message(&bridge) else {
        panic!("expected replacement interest snapshot")
    };
    assert_eq!(reconciled.despawns().len(), 1);
    assert!(reconciled.scripts().is_empty());
}

#[test]
fn saturated_first_peer_does_not_block_healthy_suffix_in_the_same_emit() {
    let mut fixture = fixture();
    let blocked = ConnectionId(7);
    let healthy = ConnectionId(8);
    let bridge = bridge_with(&[blocked, healthy]);
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.enqueue_outbound(blocked, vec![0]).unwrap();
    }
    let mut server = EcsIrServerReplication::new();

    let emission = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[blocked, healthy],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();

    assert_eq!(emission.blocked_peers(), &[blocked]);
    assert!(emission.terminal_failures().is_empty());
    assert!(!emission.journal_covered());
    assert_eq!(emission.retained_chunks(), 1);
    let snapshots = drain_snapshot_batches(&bridge);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].0, healthy);
    assert_eq!(snapshots[0].1.scripts().len(), 1);
    assert!(!server.peers[&blocked].initialized);
    assert!(server.peers[&healthy].initialized);
}

#[test]
fn stale_ready_peer_is_partitioned_without_blocking_a_connected_peer() {
    let mut fixture = fixture();
    let departed = ConnectionId(7);
    let healthy = ConnectionId(8);
    let bridge = bridge_with(&[departed, healthy]);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[departed, healthy],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
    assert!(bridge.disconnect_peer(departed));
    set_health(&mut fixture, 222);
    let owner = script_owner(&fixture, fixture.entity);
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: Vec::new(),
        fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
    };

    let emission = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[departed, healthy],
            &bridge,
            &mutations,
        )
        .unwrap();

    assert_eq!(emission.ready_peers(), &[healthy]);
    assert!(emission.journal_covered());
    assert!(!server.peers.contains_key(&departed));
    let snapshots = drain_snapshot_batches(&bridge);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].0, healthy);
    assert_eq!(snapshots[0].1.scripts().len(), 1);
}

#[test]
fn onboarding_resumes_after_exceeding_the_remaining_peer_queue_budget() {
    let mut fixture = fixture_with_count(MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1);
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER - 1 {
        bridge.enqueue_outbound(peer, vec![0]).unwrap();
    }
    let mut server = EcsIrServerReplication::new();

    let partial = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(partial.blocked_peers(), &[peer]);
    assert!(!partial.journal_covered());
    assert_eq!(partial.retained_chunks(), 1);
    assert!(
        server.peers[&peer]
            .fully_emitted_membership_revision
            .is_none()
    );
    let first = drain_snapshot_batches(&bridge);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1.scripts().len(), MAX_SCRIPT_SNAPSHOTS_PER_BATCH);

    let completed = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(completed.blocked_peers().is_empty());
    assert!(completed.journal_covered());
    assert_eq!(completed.retained_chunks(), 1);
    let continuation = drain_snapshot_batches(&bridge);
    assert_eq!(continuation.len(), 1);
    assert_eq!(continuation[0].1.scripts().len(), 1);
    assert!(server.peers[&peer].initialized);
    assert!(server.peers[&peer].fully_emitted_interest_source.is_some());
}

#[test]
fn terminal_peer_failure_is_reported_without_stopping_healthy_suffix() {
    let mut fixture = fixture();
    let offender = ConnectionId(7);
    let healthy = ConnectionId(8);
    let bridge = bridge_with(&[offender, healthy]);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[offender, healthy],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
    let offender_baseline = server.peers.get_mut(&offender).unwrap();
    offender_baseline.next_sequence = None;
    offender_baseline.last_retained_sequence = NonZeroU64::new(u64::MAX);
    set_health(&mut fixture, 333);
    let owner = script_owner(&fixture, fixture.entity);
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: Vec::new(),
        fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
    };

    let emission = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[offender, healthy],
            &bridge,
            &mutations,
        )
        .unwrap();

    assert!(emission.blocked_peers().is_empty());
    assert!(emission.journal_covered());
    assert_eq!(emission.terminal_failures().len(), 1);
    assert_eq!(emission.terminal_failures()[0].peer(), offender);
    assert_eq!(
        emission.terminal_failures()[0].error(),
        &EcsIrServerError::SequenceExhausted
    );
    assert!(!server.peers.contains_key(&offender));
    assert!(server.peers.contains_key(&healthy));
    assert_eq!(server.retained_entities, 1);
    assert_eq!(server.retained_script_fingerprints, 1);
    assert_retained_counts(&server);
    let snapshots = drain_snapshot_batches(&bridge);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].0, healthy);
    assert_eq!(snapshots[0].1.scripts().len(), 1);
}

#[test]
fn global_backpressure_preserves_earlier_terminal_failure_and_journal() {
    let mut fixture = fixture();
    let offender = ConnectionId(7);
    let healthy = ConnectionId(8);
    let filler_peers = (0..MAX_REPLICATION_BRIDGE_BATCHES
        / MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER)
        .map(|offset| ConnectionId(100 + offset as u64))
        .collect::<Vec<_>>();
    let mut all_peers = vec![offender, healthy];
    all_peers.extend(filler_peers.iter().copied());
    let bridge = bridge_with(&all_peers);
    let mut server = EcsIrServerReplication::new();
    server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[offender, healthy],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(drain_snapshot_batches(&bridge).len(), 2);
    let offender_baseline = server.peers.get_mut(&offender).unwrap();
    offender_baseline.next_sequence = None;
    offender_baseline.last_retained_sequence = NonZeroU64::new(u64::MAX);
    set_health(&mut fixture, 444);
    let owner = script_owner(&fixture, fixture.entity);
    let mutations = ScriptMutationBatch {
        full_resync_required: false,
        owner_resyncs: Vec::new(),
        fields: vec![ScriptFieldMutation { owner, field_id: 1 }],
    };
    fill_bridge_to_one_free_batch(&bridge, &filler_peers);
    let last_filler = *filler_peers.last().unwrap();
    bridge.enqueue_outbound(last_filler, vec![0]).unwrap();

    let emission = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[offender, healthy],
            &bridge,
            &mutations,
        )
        .unwrap();

    assert_eq!(
        emission.global_backpressure(),
        Some(&ReplicationBridgeError::QueueCapacity)
    );
    assert!(!emission.journal_covered());
    assert_eq!(emission.terminal_failures().len(), 1);
    assert_eq!(emission.terminal_failures()[0].peer(), offender);
    assert_eq!(
        emission.terminal_failures()[0].error(),
        &EcsIrServerError::SequenceExhausted
    );
    assert!(!server.peers.contains_key(&offender));
    assert!(server.peers.contains_key(&healthy));
    assert_retained_counts(&server);
}

#[test]
fn zero_ready_reconciliation_releases_only_the_ecs_ir_registry_domain() {
    let mut fixture = fixture();
    let bridge = bridge_with(&[]);
    let mut server = EcsIrServerReplication::new();
    fixture
        .world
        .resource_mut::<NetworkEntityRegistry>()
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [fixture.entity])
        .unwrap();
    let stable_id = fixture
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(fixture.entity)
        .unwrap();

    let initial = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(initial.journal_covered());
    assert!(
        fixture
            .world
            .resource::<NetworkEntityRegistry>()
            .domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity)
    );

    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap();
    let released = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(released.journal_covered());
    let registry = fixture.world.resource::<NetworkEntityRegistry>();
    assert_eq!(registry.id_for(fixture.entity), Some(stable_id));
    assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, fixture.entity));
    assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, fixture.entity));
}

#[test]
fn registry_replacement_is_fail_closed_until_active_peer_state_is_removed() {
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
    let first_instance = fixture.world.resource::<NetworkEntityRegistry>().instance();
    fixture.world.insert_resource(NetworkEntityRegistry::new());
    let replacement_instance = fixture.world.resource::<NetworkEntityRegistry>().instance();
    assert_ne!(first_instance, replacement_instance);

    assert_eq!(
        server.emit(
            &mut fixture.world,
            &fixture.catalog,
            &[peer],
            &bridge,
            &ScriptMutationBatch::default(),
        ),
        Err(EcsIrServerError::RegistryInstanceChanged {
            previous: first_instance,
            current: replacement_instance,
        })
    );

    assert!(bridge.disconnect_peer(peer));
    assert!(server.remove_peer(peer));
    let reconciled = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(reconciled.journal_covered());
    assert_eq!(server.registry_instance, Some(replacement_instance));
}

#[test]
fn chunking_preserves_reliable_sequence_and_partial_backpressure_baseline() {
    let peer = ConnectionId(7);
    let bridge = bridge_with(&[peer]);
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER - 1 {
        bridge.enqueue_outbound(peer, vec![1]).unwrap();
    }
    let count = MAX_SCRIPT_SNAPSHOTS_PER_BATCH + 1;
    let catalog = super::dependencies::chunk_catalog(1);
    let (mut baseline, keys) = removal_baseline(count);
    let mut pending = PendingChunk::new(Default::default());
    let mut report = PeerEmission {
        chunks: 0,
        bytes: 0,
    };
    for key in keys {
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
    assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(1));
    assert_eq!(baseline.script_fingerprints.len(), 1);
    assert_eq!(
        flush_chunk(
            peer,
            &mut baseline,
            &mut pending,
            &bridge,
            &mut report,
            &catalog
        ),
        Err(EcsIrServerError::PeerBridge {
            peer,
            source: ReplicationBridgeError::PeerQueueCapacity,
        })
    );
    assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(1));
    assert_eq!(baseline.script_fingerprints.len(), 1);

    let continuation = bridge_with(&[peer]);
    let remaining = *baseline.script_fingerprints.keys().next().unwrap();
    let mut pending = PendingChunk::new(Default::default());
    push_change(
        Change::Remove(remaining),
        peer,
        &mut baseline,
        &mut pending,
        &continuation,
        &mut report,
        &catalog,
    )
    .unwrap();
    flush_chunk(
        peer,
        &mut baseline,
        &mut pending,
        &continuation,
        &mut report,
        &catalog,
    )
    .unwrap();
    assert_eq!(baseline.last_retained_sequence, NonZeroU64::new(2));
    assert!(baseline.script_fingerprints.is_empty());
    let (_, EcsIrMessage::Snapshot(batch)) = take_message(&continuation) else {
        panic!("expected continuation")
    };
    assert_eq!(batch.sequence(), NonZeroU64::new(2).unwrap());
}

#[test]
fn one_chunk_never_crosses_the_application_byte_ceiling() {
    let key = EcsIrScriptKey::new(NetworkEntityId::new(1).unwrap(), 1).unwrap();
    let bytes = vec![0; MAX_APPLICATION_PAYLOAD_BYTES / 2];
    let fingerprint = ScriptSnapshotFingerprint::from_encoded(&bytes);
    let mut pending = PendingChunk::new(Default::default());
    let first = Change::Script(key, fingerprint, bytes.clone(), None);
    assert!(pending.can_push(&first));
    pending.push(first);
    assert!(!pending.can_push(&Change::Script(key, fingerprint, bytes, None)));
    assert!(pending.encoded_bytes <= MAX_APPLICATION_PAYLOAD_BYTES);
}
