use super::*;
use acacia_net::authority::NetworkOwner;
use acacia_net::replication::{EcsIrEntityOwner, InboundEntityDomain};
use std::num::NonZeroU64;

fn owner(world: &World, entity: Entity) -> Option<ConnectionId> {
    world
        .get_component::<NetworkOwner>(entity)
        .map(|owner| owner.0)
}

#[test]
fn rust_script_context_queries_the_live_mapping_and_owner() {
    use acacia_net::replication::NetworkScriptExt;
    use acacia_script_rs::access::{EventAccessRegistry, ResourceAccessRegistry};
    use acacia_script_rs::ctx::ScriptSeams;
    let mut target = Fixture::new(false);
    let entity = target.world.spawn();
    let id = NetworkEntityId::new(u64::MAX).unwrap();
    target
        .world
        .resource_mut::<NetworkEntityMappings>()
        .insert(PEER, id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    target
        .world
        .add_component(entity, NetworkOwner(ConnectionId(1 << 63)));
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<NetworkEntityMappings>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    {
        let ctx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&target.world),
            &seams,
        );
        let identity = ctx.network_identity(entity).unwrap();
        assert_eq!(ctx.network_entity(id), Some(entity));
        assert_eq!(identity.network_id, id);
        assert_eq!(identity.owner, Some(ConnectionId(1 << 63)));
    }
    target.world.remove_component::<NetworkOwner>(entity);
    let ctx = ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&target.world),
        &seams,
    );
    assert_eq!(ctx.network_identity(entity).unwrap().owner, None);
}

#[test]
fn native_and_mixed_worlds_replicate_owner_transfers_without_script_mutations() {
    for mixed in [false, true] {
        let mut source = Fixture::new(mixed);
        let mut target = Fixture::new(mixed);
        let entity = source.spawn(100, mixed);
        let bridge = bridge();
        let mut server = EcsIrServerReplication::new();
        let mut client = EcsIrClientReplication::default();
        source
            .world
            .add_component(entity, NetworkOwner(ConnectionId(u64::MAX)));
        emit(&mut server, &mut source, &bridge);
        let initial = take_batch(&bridge);
        let id = initial.spawns()[0];
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &initial)
            .unwrap();
        let replica = target.replica(id);
        assert_eq!(owner(&target.world, replica), Some(ConnectionId(u64::MAX)));

        for next in [Some(ConnectionId(1 << 63)), None] {
            if let Some(next) = next {
                source.world.add_component(entity, NetworkOwner(next));
            } else {
                source.world.remove_component::<NetworkOwner>(entity);
            }
            emit(&mut server, &mut source, &bridge);
            let update = take_batch(&bridge);
            assert!(update.scripts().is_empty());
            assert!(update.spawns().is_empty());
            assert_eq!(update.owners(), &[EcsIrEntityOwner::new(id, next).unwrap()]);
            client
                .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
                .unwrap();
            assert_eq!(owner(&target.world, replica), next);
            assert_eq!(target.read(replica).health, 100);
        }
        emit(&mut server, &mut source, &bridge);
        assert!(bridge.next_outbound_len().unwrap().is_none());
    }
}

#[test]
fn ownership_backpressure_retries_and_late_join_observes_current_owner() {
    let mut source = Fixture::new(false);
    let entity = source.spawn(100, false);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    emit(&mut server, &mut source, &bridge);
    let initial = take_batch(&bridge);
    let id = initial.spawns()[0];
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.enqueue_outbound(PEER, vec![0]).unwrap();
    }
    source
        .world
        .add_component(entity, NetworkOwner(ConnectionId(u64::MAX)));
    let report = server
        .emit(
            &mut source.world,
            &source.catalog,
            &[PEER],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(report.blocked_peers(), &[PEER]);
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        assert_eq!(take_bytes(&bridge), [0]);
    }
    emit(&mut server, &mut source, &bridge);
    let update = take_batch(&bridge);
    assert_eq!(
        update.owners(),
        &[EcsIrEntityOwner::new(id, Some(ConnectionId(u64::MAX))).unwrap()]
    );

    let late = ConnectionId(8);
    bridge.connect_peer(late).unwrap();
    server
        .emit(
            &mut source.world,
            &source.catalog,
            &[PEER, late],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    let mut bytes = vec![0; bridge.next_outbound_len().unwrap().unwrap()];
    let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
    assert_eq!(lease.peer, late);
    bridge.complete_outbound(lease.id, true).unwrap();
    let EcsIrMessage::Snapshot(batch) = decode_ecs_ir_message(&bytes).unwrap() else {
        panic!("expected snapshot")
    };
    let mut target = Fixture::new(false);
    let mut client = EcsIrClientReplication::default();
    client
        .apply_snapshot(&mut target.world, late, &target.catalog, &batch)
        .unwrap();
    let replica = target
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(late, id)
        .unwrap()
        .unwrap();
    assert_eq!(owner(&target.world, replica), Some(ConnectionId(u64::MAX)));
}

#[test]
fn unknown_ownership_target_rejects_the_whole_script_batch() {
    let mut source = Fixture::new(false);
    let mut target = Fixture::new(false);
    let entity = source.spawn(100, false);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    let initial = take_batch(&bridge);
    let id = initial.spawns()[0];
    client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &initial)
        .unwrap();
    let replica = target.replica(id);
    let mut player = source.read(entity);
    player.health = 3;
    source.write(entity, player);
    emit(&mut server, &mut source, &bridge);
    let update = take_batch(&bridge)
        .with_owners(vec![
            EcsIrEntityOwner::new(NetworkEntityId::new(u64::MAX).unwrap(), Some(PEER)).unwrap(),
        ])
        .unwrap();
    assert!(
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
            .is_err()
    );
    assert_eq!(target.read(replica).health, 100);
    assert_eq!(owner(&target.world, replica), None);
    assert_eq!(client.last_applied(PEER), Some(initial.sequence()));
}

#[test]
fn shared_entity_restores_local_owner_when_replication_releases_it() {
    let mut target = Fixture::new(false);
    let entity = target.world.spawn();
    let id = NetworkEntityId::new(u64::MAX).unwrap();
    target
        .world
        .add_component(entity, NetworkOwner(ConnectionId(99)));
    target
        .world
        .resource_mut::<NetworkEntityMappings>()
        .insert(PEER, id, entity, InboundEntityDomain::Components)
        .unwrap();
    let batch = EcsIrSnapshotBatch::new(
        NonZeroU64::MIN,
        Default::default(),
        vec![id],
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
    .with_owners(vec![EcsIrEntityOwner::new(id, Some(PEER)).unwrap()])
    .unwrap();
    let mut client = EcsIrClientReplication::default();
    client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &batch)
        .unwrap();
    assert_eq!(owner(&target.world, entity), Some(PEER));
    client.clear_peer(&mut target.world, PEER).unwrap();
    assert!(target.world.is_alive(entity));
    assert_eq!(owner(&target.world, entity), Some(ConnectionId(99)));
}
