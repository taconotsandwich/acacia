use super::*;
use crate::ready_pair::{PEER, ReadyPair};
use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::schedule::Schedule;
use acacia_ffi_abi::{Out, out_value};
use acacia_net::NetPlugin;
use acacia_net::core::net::{NetSession, SessionRole};
use acacia_net::engine::{connection_id, connection_id_raw};
use acacia_net::replication::{
    NetworkEntityMappings, NetworkEntityRegistry, NetworkScriptCommands, ReplicationBridgeSession,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::{
    access::ffi_entity,
    world_ptr::{cross_world, enter_world},
};
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};

fn identity_of(entity: Entity) -> Result<FfiNetworkIdentity, u32> {
    match out_value(|out| acacia_net_entity_identity(ffi_entity(entity), out)) {
        (0, snapshot) => Ok(snapshot),
        (status, _) => Err(status),
    }
}

fn find_entity(id: u64) -> FfiEntity {
    let mut resolved = FfiEntity(u64::MAX);
    assert_eq!(acacia_net_entity_find(id, Out::from(&mut resolved)), 0);
    resolved
}

#[test]
fn identity_ffi_reads_live_full_width_ids_and_enforces_authority() {
    let mut world = World::new();
    let entity = world.spawn();
    let reserved = world.spawn();
    let id = NetworkEntityId::new(u64::MAX).unwrap();
    let peer = connection_id(1 << 63);
    let mut mappings = NetworkEntityMappings::new();
    mappings.insert(peer, id, entity).unwrap();
    mappings
        .reserve(peer, NetworkEntityId::new(u64::MAX - 1).unwrap(), reserved)
        .unwrap();
    world.insert_resource(mappings);
    enter_world(&mut world, |scope| {
        let mut snapshot = identity_of(entity).unwrap();
        assert_eq!(snapshot.network_id, u64::MAX);
        assert_eq!(find_entity(u64::MAX).0, ffi_entity(entity).0);
        assert_eq!(find_entity(u64::MAX - 1).0, 0);
        assert_eq!(snapshot.owner, 0);
        snapshot = identity_of(reserved).unwrap();
        assert_eq!(snapshot.network_id, 0);
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), connection_id_raw(peer)),
            net_status::Conflict
        );

        let bridge = ReplicationBridgeSession::new();
        bridge.transition(SessionRole::Server, 1).unwrap();
        bridge.connect_peer(peer).unwrap();
        let mut registry = NetworkEntityRegistry::new();
        registry.reconcile([entity]).unwrap();
        scope.with_mut(|world| {
            world.insert_resource(bridge);
            world.insert_resource(registry);
            world.insert_resource(NetworkScriptCommands::default());
        });
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), 99),
            net_status::NotConnected
        );
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), connection_id_raw(peer)),
            0
        );
        snapshot = identity_of(entity).unwrap();
        assert_eq!(snapshot.owner, connection_id_raw(peer));
        assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), 0), 0);
        snapshot = identity_of(entity).unwrap();
        assert_eq!(snapshot.owner, 0);
        scope.with_mut(|world| {
            let mut deferred = DeferredWorldScope::enter(world);
            cross_world(deferred.world(), || {
                assert_eq!(
                    acacia_net_entity_set_owner(ffi_entity(entity), connection_id_raw(peer)),
                    0
                );
                snapshot = identity_of(entity).unwrap();
            });
            assert_eq!(snapshot.owner, 0);
            deferred.commit();
            flush_core_commands(world);
            snapshot = cross_world(world, || identity_of(entity)).unwrap();
            assert_eq!(snapshot.owner, connection_id_raw(peer));
            {
                let mut discarded = DeferredWorldScope::enter(world);
                let status = cross_world(discarded.world(), || acacia_net_entity_set_owner(ffi_entity(entity), 0));
                assert_eq!(status, 0);
            }
            flush_core_commands(world);
            snapshot = cross_world(world, || identity_of(entity)).unwrap();
            assert_eq!(snapshot.owner, connection_id_raw(peer));
        });
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(identity_of(entity).err(), Some(StatusCode::EntityDead as u32));
        assert_eq!(
            acacia_net_entity_identity(ffi_entity(reserved), Out::null()),
            StatusCode::InvalidArgument as u32
        );
        assert_eq!(peek_last_error(), "out_identity: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn peer_disconnect_ffi_reaches_the_session_only_from_the_authority_on_commit() {
    /// The disconnects the session has carried out once a frame has pumped it.
    fn disconnects(schedule: &mut Schedule, world: &mut World) -> u64 {
        schedule.run_once(world);
        world.resource::<NetSession>().stats().disconnect_commands
    }

    let peer = connection_id(1 << 63);
    let mut app = Box::new(App::new());
    app.add_plugin(NetPlugin::new().same_thread());
    app.world.insert_resource(NetworkScriptCommands::default());
    let bridge = app.world.resource::<ReplicationBridgeSession>().clone();
    let App { world, schedule, .. } = &mut *app;
    enter_world(world, |scope| {
        assert_eq!(acacia_net_peer_disconnect(0), StatusCode::InvalidArgument as u32);
        assert_eq!(
            acacia_net_peer_disconnect(connection_id_raw(peer)),
            net_status::Conflict
        );
        bridge.transition(SessionRole::Client, 1).unwrap();
        assert_eq!(
            acacia_net_peer_disconnect(connection_id_raw(peer)),
            net_status::Conflict
        );
        bridge.transition(SessionRole::Server, 2).unwrap();
        assert_eq!(acacia_net_peer_disconnect(connection_id_raw(peer)), 0);
        scope.with_mut(|world| {
            let disconnect_in = |deferred: &mut DeferredWorldScope<'_>| {
                cross_world(deferred.world(), || acacia_net_peer_disconnect(connection_id_raw(peer)))
            };
            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            flush_core_commands(world);
            assert_eq!(disconnects(schedule, world), 0);

            bridge.connect_peer(peer).unwrap();
            {
                let mut discarded = DeferredWorldScope::enter(world);
                assert_eq!(disconnect_in(&mut discarded), 0);
            }
            flush_core_commands(world);
            assert_eq!(disconnects(schedule, world), 0);
            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            assert_eq!(disconnects(schedule, world), 0);
            flush_core_commands(world);
            assert_eq!(disconnects(schedule, world), 1);

            let mut deferred = DeferredWorldScope::enter(world);
            assert_eq!(disconnect_in(&mut deferred), 0);
            deferred.commit();
            bridge.transition(SessionRole::Server, 3).unwrap();
            bridge.connect_peer(peer).unwrap();
            flush_core_commands(world);
            assert_eq!(disconnects(schedule, world), 1);
        });
        assert_eq!(acacia_net_peer_disconnect(connection_id_raw(peer)), 0);
        scope.with_mut(|world| assert_eq!(disconnects(schedule, world), 2));
    })
    .expect("no world is bound");
    app.shutdown().expect("network test app shutdown");
}

#[test]
fn peer_ready_ffi_follows_the_bridge_session() {
    assert_eq!(acacia_net_peer_ready(connection_id_raw(PEER)), 0);
    let mut pair = ReadyPair::new();
    let ready = |world: &mut World| {
        enter_world(world, |_| {
            [connection_id_raw(PEER), connection_id_raw(PEER) + 1].map(|peer| acacia_net_peer_ready(peer))
        })
        .expect("no world is bound")
    };
    assert_eq!(ready(&mut pair.server.world), [1, 0]);
    assert_eq!(ready(&mut pair.client.world), [1, 0]);
    pair.server
        .world
        .resource::<ReplicationBridgeSession>()
        .disconnect_peer(PEER);
    assert_eq!(ready(&mut pair.server.world), [0, 0]);
}
