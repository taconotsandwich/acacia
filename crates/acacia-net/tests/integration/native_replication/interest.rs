use super::*;
use acacia_net::NetError;
use acacia_net::authority::NetworkOwner;
use acacia_net::interest::plugin::net_interest_update;
use acacia_net::interest::{InterestConfig, InterestTracker, NetworkInterest, NetworkVisibility};
use glam::Vec3;

#[test]
fn interest_cleans_departed_peers_dead_entities_and_previous_sessions() {
    let mut world = World::new();
    let entity = world.spawn();
    let bridge = bridge();
    world.insert_resource(bridge.clone());
    world.insert_resource(InterestTracker::new(InterestConfig::default()));
    world.track(entity, Vec3::ZERO, NetworkVisibility::Spatial).unwrap();
    world.subscribe(PEER, entity, true).unwrap();
    net_interest_update(&mut world);
    assert_eq!(world.resource::<InterestTracker>().client_set(PEER).count(), 1);
    assert!(bridge.disconnect_peer(PEER));
    net_interest_update(&mut world);
    assert!(!world.resource::<InterestTracker>().has_client(PEER));
    assert!(world.resource::<InterestTracker>().pending_spawns().is_empty());
    bridge.connect_peer(PEER).unwrap();
    net_interest_update(&mut world);
    assert_eq!(world.resource::<InterestTracker>().client_set(PEER).count(), 0);
    world.subscribe(PEER, entity, true).unwrap();
    net_interest_update(&mut world);
    bridge.transition(SessionRole::Server, 2).unwrap();
    bridge.connect_peer(PEER).unwrap();
    net_interest_update(&mut world);
    assert_eq!(world.resource::<InterestTracker>().client_set(PEER).count(), 0);
    world.despawn(entity);
    net_interest_update(&mut world);
    assert!(!world.resource::<InterestTracker>().grid().contains(entity));
    assert!(matches!(
        world.subscribe(PEER, entity, true),
        Err(NetError::Transport(_))
    ));
}

#[test]
fn script_interest_gates_spawns_refreshes_reentry_and_follows_ownership() {
    for mixed in [false, true] {
        let mut source = Fixture::new(mixed);
        let mut target = Fixture::new(mixed);
        let near = source.spawn(10, mixed);
        let far = source.spawn(20, mixed);
        let private = source.spawn(30, mixed);
        source.world.add_component(private, NetworkOwner(PEER));
        let bridge = bridge();
        source.world.insert_resource(bridge.clone());
        source
            .world
            .insert_resource(InterestTracker::new(InterestConfig::new(50.0)));
        let mut server = EcsIrServerReplication::new();
        let mut client = EcsIrClientReplication::default();

        // Even a peer not yet registered by the interest system receives no entities.
        emit(&mut server, &mut source, &bridge);
        assert_eq!(bridge.next_outbound_len().unwrap(), None);
        source
            .world
            .track(near, Vec3::ZERO, NetworkVisibility::Spatial)
            .unwrap();
        source
            .world
            .track(far, Vec3::splat(500.0), NetworkVisibility::Spatial)
            .unwrap();
        source
            .world
            .track(private, Vec3::splat(500.0), NetworkVisibility::OwnerOnly)
            .unwrap();
        source.world.set_view(PEER, Vec3::ZERO, 50.0).unwrap();
        assert!(matches!(
            source.world.set_view(PEER, Vec3::ZERO, f32::NAN),
            Err(NetError::Transport(_))
        ));
        assert_eq!(
            source.world.set_explicit(ConnectionId(123)),
            Err(NetError::NotConnected)
        );
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        let first = take_batch(&bridge);
        let id = |world: &World, entity| world.resource::<NetworkEntityRegistry>().id_for(entity).unwrap();
        let near_id = id(&source.world, near);
        let far_id = id(&source.world, far);
        let private_id = id(&source.world, private);
        assert_eq!(first.spawns(), [near_id, private_id]);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &first)
            .unwrap();
        assert_eq!(target.read(target.replica(near_id)).health, 10);

        source.world.subscribe(PEER, far, true).unwrap();
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        let entered = take_batch(&bridge);
        assert_eq!(entered.spawns(), [far_id]);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &entered)
            .unwrap();
        let old_replica = target.replica(far_id);
        source.world.subscribe(PEER, far, false).unwrap();
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        let exited = take_batch(&bridge);
        assert_eq!(exited.despawns(), [far_id]);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &exited)
            .unwrap();
        assert!(!target.world.is_alive(old_replica));
        source.write(
            far,
            Player {
                health: 71,
                ..source.read(far)
            },
        );
        source.world.subscribe(PEER, far, true).unwrap();
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &take_batch(&bridge))
            .unwrap();
        assert_eq!(target.read(target.replica(far_id)).health, 71);

        let late = ConnectionId(u64::MAX);
        bridge.connect_peer(late).unwrap();
        net_interest_update(&mut source.world);
        server
            .emit(
                &mut source.world,
                &source.catalog,
                &[PEER, late],
                &bridge,
                &ScriptMutationBatch::default(),
            )
            .unwrap();
        assert_eq!(bridge.next_outbound_len().unwrap(), None);
        source.world.add_component(private, NetworkOwner(late));
        source.world.subscribe(PEER, private, true).unwrap();
        net_interest_update(&mut source.world);
        assert!(
            !source
                .world
                .resource::<InterestTracker>()
                .client_set(PEER)
                .any(|entity| entity == private)
        );
        assert!(
            source
                .world
                .resource::<InterestTracker>()
                .client_set(late)
                .any(|entity| entity == private)
        );
        emit(&mut server, &mut source, &bridge);
        assert_eq!(take_batch(&bridge).despawns(), [private_id]);

        source.world.untrack(far).unwrap();
        source.world.despawn(private);
        net_interest_update(&mut source.world);
        let tracker = source.world.resource::<InterestTracker>();
        assert_eq!(tracker.client_set(PEER).collect::<Vec<_>>(), [near]);
        assert_eq!(tracker.client_set(late).count(), 0);
    }
}
