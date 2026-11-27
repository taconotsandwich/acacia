use super::*;
use acacia_net::authority::NetworkOwner;
use acacia_net::interest::plugin::net_interest_update;
use acacia_net::interest::{
    InterestConfig, InterestError, InterestTracker, NetworkInterestExt, NetworkRelevancy,
};
use glam::Vec3;

#[test]
fn interest_cleans_departed_peers_dead_entities_and_previous_sessions() {
    let mut world = World::new();
    let entity = world.spawn();
    let bridge = bridge();
    world.insert_resource(bridge.clone());
    world.insert_resource(InterestTracker::new(InterestConfig::default()));
    {
        let tracker = world.network_interest().unwrap();
        tracker
            .set_entity_interest(entity, Vec3::ZERO, NetworkRelevancy::Default)
            .unwrap();
        tracker.set_subscription(PEER, entity, true).unwrap();
    }
    net_interest_update(&mut world);
    assert_eq!(
        world.resource::<InterestTracker>().client_set(PEER).count(),
        1
    );
    assert!(bridge.disconnect_peer(PEER));
    net_interest_update(&mut world);
    assert!(!world.resource::<InterestTracker>().has_client(PEER));
    assert!(
        world
            .resource::<InterestTracker>()
            .pending_spawns()
            .is_empty()
    );
    bridge.connect_peer(PEER).unwrap();
    net_interest_update(&mut world);
    assert_eq!(
        world.resource::<InterestTracker>().client_set(PEER).count(),
        0
    );
    world
        .network_interest()
        .unwrap()
        .set_subscription(PEER, entity, true)
        .unwrap();
    net_interest_update(&mut world);
    bridge.transition(ReplicationBridgeRole::Server, 2).unwrap();
    bridge.connect_peer(PEER).unwrap();
    net_interest_update(&mut world);
    assert_eq!(
        world.resource::<InterestTracker>().client_set(PEER).count(),
        0
    );
    world.despawn(entity);
    net_interest_update(&mut world);
    assert!(!world.resource::<InterestTracker>().grid().contains(entity));
    assert_eq!(
        world
            .network_interest()
            .unwrap()
            .set_subscription(PEER, entity, true),
        Err(InterestError::UnknownEntity)
    );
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
        {
            let interest = source.world.network_interest().unwrap();
            interest
                .set_entity_interest(near, Vec3::ZERO, NetworkRelevancy::Default)
                .unwrap();
            interest
                .set_entity_interest(far, Vec3::splat(500.0), NetworkRelevancy::Default)
                .unwrap();
            interest
                .set_entity_interest(private, Vec3::splat(500.0), NetworkRelevancy::OwnerOnly)
                .unwrap();
            interest
                .set_client_view(PEER, Some((Vec3::ZERO, 50.0)))
                .unwrap();
            assert_eq!(
                interest.set_client_view(PEER, Some((Vec3::ZERO, f32::NAN))),
                Err(InterestError::InvalidView)
            );
            assert_eq!(
                interest.set_client_view(ConnectionId(123), None),
                Err(InterestError::UnknownClient)
            );
        }
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        let first = take_batch(&bridge);
        let id = |world: &World, entity| {
            world
                .resource::<NetworkEntityRegistry>()
                .id_for(entity)
                .unwrap()
        };
        let near_id = id(&source.world, near);
        let far_id = id(&source.world, far);
        let private_id = id(&source.world, private);
        assert_eq!(first.spawns(), [near_id, private_id]);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &first)
            .unwrap();
        assert_eq!(target.read(target.replica(near_id)).health, 10);

        source
            .world
            .network_interest()
            .unwrap()
            .set_subscription(PEER, far, true)
            .unwrap();
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        let entered = take_batch(&bridge);
        assert_eq!(entered.spawns(), [far_id]);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &entered)
            .unwrap();
        let old_replica = target.replica(far_id);
        source
            .world
            .network_interest()
            .unwrap()
            .set_subscription(PEER, far, false)
            .unwrap();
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
        source
            .world
            .network_interest()
            .unwrap()
            .set_subscription(PEER, far, true)
            .unwrap();
        net_interest_update(&mut source.world);
        emit(&mut server, &mut source, &bridge);
        client
            .apply_snapshot(
                &mut target.world,
                PEER,
                &target.catalog,
                &take_batch(&bridge),
            )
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
        source
            .world
            .network_interest()
            .unwrap()
            .set_subscription(PEER, private, true)
            .unwrap();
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

        source.world.network_interest().unwrap().untrack_entity(far);
        source.world.despawn(private);
        net_interest_update(&mut source.world);
        let tracker = source.world.resource::<InterestTracker>();
        assert_eq!(tracker.client_set(PEER).collect::<Vec<_>>(), [near]);
        assert_eq!(tracker.client_set(late).count(), 0);
    }
}

#[cfg(feature = "script-bridge")]
#[test]
fn rust_script_and_managed_abi_control_the_same_interest_tracker() {
    use acacia_net::ffi::{
        acacia_net_interest_subscribe, acacia_net_interest_track, acacia_net_interest_view,
    };
    use acacia_script_rs::access::{EventAccessRegistry, ResourceAccessRegistry};
    use acacia_script_rs::ctx::ScriptSeams;
    use acacia_scripting_core::ffi::{access::ffi_entity, world_ptr::enter_world};
    let mut world = World::new();
    let entity = world.spawn();
    let bridge = bridge();
    world.insert_resource(bridge.clone());
    world.insert_resource(InterestTracker::new(InterestConfig::default()));
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<InterestTracker>();
    resources.register::<ReplicationBridgeSession>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    {
        let mut ctx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        let mut interest = ctx.network_interest().unwrap();
        interest
            .set_entity_interest(entity, Vec3::ZERO, NetworkRelevancy::Default)
            .unwrap();
        interest.set_client_view(PEER, None).unwrap();
    }
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_net_interest_subscribe(PEER.0, ffi_entity(entity), 1),
            0
        );
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<InterestTracker>()
                    .client_set(PEER)
                    .collect::<Vec<_>>(),
                [entity]
            );
        });
        // Updating an existing actor must move its grid entry and change visibility
        // while retaining the explicit subscription created through the Rust host.
        for (visibility, visible) in [(2, false), (1, true), (0, true)] {
            assert_eq!(
                acacia_net_interest_track(ffi_entity(entity), 500.0, 0.0, 0.0, visibility),
                0
            );
            scope.with_mut(|world| {
                net_interest_update(world);
                let tracker = world.resource::<InterestTracker>();
                assert_eq!(tracker.grid().len(), 1);
                assert_eq!(tracker.client_set(PEER).any(|item| item == entity), visible);
            });
        }
        assert_eq!(
            acacia_net_interest_subscribe(PEER.0, ffi_entity(entity), 0),
            0
        );
        assert_eq!(acacia_net_interest_view(PEER.0, 1, 0.0, 0.0, 0.0, 25.0), 0);
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<InterestTracker>().client_set(PEER).count(),
                0
            );
        });
        assert_eq!(
            acacia_net_interest_view(PEER.0, 1, 500.0, 0.0, 0.0, 25.0),
            0
        );
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<InterestTracker>()
                    .client_set(PEER)
                    .collect::<Vec<_>>(),
                [entity]
            );
        });
        assert_eq!(
            acacia_net_interest_track(ffi_entity(entity), f32::INFINITY, 0.0, 0.0, 0),
            acacia_scripting_core::StatusCode::InvalidArgument as u32
        );
        assert_eq!(
            acacia_net_interest_view(PEER.0, 2, 0.0, 0.0, 0.0, 10.0),
            acacia_scripting_core::StatusCode::InvalidArgument as u32
        );
        bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();
        assert_eq!(
            acacia_net_interest_view(PEER.0, 0, 0.0, 0.0, 0.0, 0.0),
            acacia_net::ffi::net_status::Conflict
        );
        scope.with_mut(|world| {
            let mut ctx = ScriptCtx::new(
                entity,
                0.0,
                0.0,
                0.0,
                WorldAccess::from_shared(world),
                &seams,
            );
            assert!(matches!(
                ctx.network_interest(),
                Err(InterestError::NotAuthority)
            ));
        });
    })
    .expect("no world is bound");
}
