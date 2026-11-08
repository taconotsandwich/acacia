use super::*;
use crate::replication::{
    InboundEntityDomain, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
    NetworkEntityRegistryDomain, ReplicationBridgeRole, ReplicationBridgeSession,
};
use acacia_ecs::World;
use acacia_scripting_core::ffi::{
    access::ffi_entity,
    world_ptr::{cross_world, enter_world},
};
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};

#[test]
fn identity_ffi_reads_live_full_width_ids_and_enforces_authority() {
    let mut world = World::new();
    let entity = world.spawn();
    let reserved = world.spawn();
    let id = NetworkEntityId::new(u64::MAX).unwrap();
    let peer = ConnectionId(1 << 63);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(peer, id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    mappings
        .reserve(
            peer,
            NetworkEntityId::new(u64::MAX - 1).unwrap(),
            reserved,
            InboundEntityDomain::EcsIr,
        )
        .unwrap();
    world.insert_resource(mappings);
    let mut snapshot = FfiNetworkIdentity::default();
    enter_world(&mut world, |scope| {
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.network_id, u64::MAX);
        let mut resolved = FfiEntity(0);
        assert_eq!(
            unsafe { acacia_net_entity_find(u64::MAX, &mut resolved) },
            0
        );
        assert_eq!(resolved.0, ffi_entity(entity).0);
        assert_eq!(
            unsafe { acacia_net_entity_find(u64::MAX - 1, &mut resolved) },
            0
        );
        assert_eq!(resolved.0, 0);
        assert_eq!(snapshot.owner, 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(reserved), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.network_id, 0);
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), peer.0),
            net_status::Conflict
        );

        let bridge = ReplicationBridgeSession::new();
        bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
        bridge.connect_peer(peer).unwrap();
        let mut registry = NetworkEntityRegistry::new();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
            .unwrap();
        scope.with_mut(|world| {
            world.insert_resource(bridge);
            world.insert_resource(registry);
            world.insert_resource(NetworkScriptCommands::default());
        });
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), 99),
            net_status::NotConnected
        );
        assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), peer.0), 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.owner, peer.0);
        assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), 0), 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.owner, 0);
        scope.with_mut(|world| {
            let mut deferred = DeferredWorldScope::enter(world);
            cross_world(deferred.world(), || {
                assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), peer.0), 0);
                assert_eq!(
                    unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
                    0
                );
            });
            assert_eq!(snapshot.owner, 0);
            deferred.commit();
            flush_core_commands(world);
            let status = cross_world(world, || unsafe {
                acacia_net_entity_identity(ffi_entity(entity), &mut snapshot)
            });
            assert_eq!(status, 0);
            assert_eq!(snapshot.owner, peer.0);
            {
                let mut discarded = DeferredWorldScope::enter(world);
                let status = cross_world(discarded.world(), || {
                    acacia_net_entity_set_owner(ffi_entity(entity), 0)
                });
                assert_eq!(status, 0);
            }
            flush_core_commands(world);
            let status = cross_world(world, || unsafe {
                acacia_net_entity_identity(ffi_entity(entity), &mut snapshot)
            });
            assert_eq!(status, 0);
            assert_eq!(snapshot.owner, peer.0);
        });
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            StatusCode::EntityDead as u32
        );
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(reserved), std::ptr::null_mut()) },
            StatusCode::InvalidArgument as u32
        );
    })
    .expect("no world is bound");
}

#[test]
fn peer_disconnect_ffi_reaches_the_session_only_from_the_authority_on_commit() {
    fn disconnects(world: &World) -> u64 {
        let net = world.resource::<crate::core::net::NetworkSession>();
        net.owner.pump();
        net.stats().disconnect_commands
    }

    let peer = ConnectionId(1 << 63);
    let mut app = Box::new(acacia_app::App::new());
    app.add_plugin(crate::NetPlugin::new().same_thread());
    app.world.insert_resource(NetworkScriptCommands::default());
    let bridge = app.world.resource::<ReplicationBridgeSession>().clone();
    enter_world(&mut app.world, |scope| {
        assert_eq!(
            acacia_net_peer_disconnect(0),
            StatusCode::InvalidArgument as u32
        );
        assert_eq!(acacia_net_peer_disconnect(peer.0), net_status::Conflict);
        bridge.transition(ReplicationBridgeRole::Client, 1).unwrap();
        assert_eq!(acacia_net_peer_disconnect(peer.0), net_status::Conflict);
        bridge.transition(ReplicationBridgeRole::Server, 2).unwrap();
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        scope.with_mut(|world| {
            let disconnect_in = |deferred: &mut DeferredWorldScope<'_>| {
                cross_world(deferred.world(), || acacia_net_peer_disconnect(peer.0))
            };
            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            flush_core_commands(world);
            assert_eq!(disconnects(world), 0);

            bridge.connect_peer(peer).unwrap();
            {
                let mut discarded = DeferredWorldScope::enter(world);
                assert_eq!(disconnect_in(&mut discarded), 0);
            }
            flush_core_commands(world);
            assert_eq!(disconnects(world), 0);
            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            assert_eq!(disconnects(world), 0);
            flush_core_commands(world);
            assert_eq!(disconnects(world), 1);

            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            bridge.transition(ReplicationBridgeRole::Server, 3).unwrap();
            bridge.connect_peer(peer).unwrap();
            flush_core_commands(world);
            assert_eq!(disconnects(world), 1);
        });
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        scope.with_mut(|world| assert_eq!(disconnects(world), 2));
    })
    .expect("no world is bound");
    app.shutdown().expect("network test app shutdown");
}
