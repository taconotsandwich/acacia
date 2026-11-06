use super::*;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{network_input_ack, set_network_owner};
use acacia_net::{NetPlugin, NetworkSession, TransportConfig};
use std::net::SocketAddr;
use std::time::Duration;

fn address(port: u16) -> SocketAddr {
    ([127, 0, 0, 1], port).into()
}

fn side(fabric: &LoopbackFabric, local: SocketAddr, role: ReplicationBridgeRole) -> Fixture {
    let mut fixture = Fixture::new(role);
    fixture
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .transition(ReplicationBridgeRole::Offline, 2)
        .unwrap();
    fixture.app.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric: fabric.clone(),
                local,
            })
            .same_thread(),
    );
    fixture
}

pub(super) fn tick(server: &mut Fixture, client: &mut Fixture) {
    for _ in 0..24 {
        server.app.update();
        client.app.update();
        let report = attach_pending_native_scripts(&mut client.app.world, &client.registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
    }
}

pub(super) fn pair() -> (Fixture, Fixture, ConnectionId, ConnectionId) {
    let fabric = LoopbackFabric::new();
    let mut server = side(&fabric, address(7101), ReplicationBridgeRole::Server);
    let mut client = side(&fabric, address(7102), ReplicationBridgeRole::Client);
    server
        .app
        .world
        .resource::<NetworkSession>()
        .start_server(address(7101))
        .unwrap();
    server.app.update();
    client
        .app
        .world
        .resource::<NetworkSession>()
        .start_client(address(7101))
        .unwrap();
    tick(&mut server, &mut client);
    let peer = server.app.world.resource::<NetworkSession>().connections()[0];
    let upstream = client.app.world.resource::<NetworkSession>().connections()[0];
    assert_eq!(
        client
            .app
            .world
            .resource::<NetworkSession>()
            .authoritative_client_id(),
        Some(peer)
    );
    assert!(
        server
            .app
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(peer)
    );
    assert!(
        client
            .app
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(upstream)
    );
    assert_eq!(
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .status()
            .local_client_id,
        Some(peer)
    );
    (server, client, peer, upstream)
}

pub(super) fn stop(fixture: &Fixture) {
    fixture
        .app
        .world
        .resource::<NetworkSession>()
        .stop_and_wait(Duration::from_secs(1))
        .unwrap();
}

#[test]
fn native_sessions_drive_script_state_rpc_and_reconnect_without_a_managed_pump() {
    let (mut server, mut client, peer, upstream) = pair();
    let entity = server.spawn();
    set_network_owner(&mut server.app.world, entity, Some(peer)).unwrap();
    tick(&mut server, &mut client);
    let id = server
        .app
        .world
        .resource::<acacia_net::replication::NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(upstream, id)
        .unwrap()
        .unwrap();
    client.at_fixed_step(9);
    client.send(replica, true, |ctx| Player::send_input(ctx, 27).unwrap());
    tick(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 27);
    assert_eq!(client.read(replica).number, 27);
    let script = ScriptTypeId::from_name(SCRIPT).0;
    assert_eq!(
        network_input_ack(&client.app.world, replica, script)
            .unwrap()
            .sequence
            .0,
        9
    );

    stop(&client);
    tick(&mut server, &mut client);
    assert!(!client.app.world.is_alive(replica));
    assert!(network_input_ack(&client.app.world, replica, script).is_none());
    assert_eq!(
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .status()
            .role,
        ReplicationBridgeRole::Offline
    );

    client
        .app
        .world
        .resource::<NetworkSession>()
        .start_client(address(7101))
        .unwrap();
    tick(&mut server, &mut client);
    let next_peer = server.app.world.resource::<NetworkSession>().connections()[0];
    let next_upstream = client.app.world.resource::<NetworkSession>().connections()[0];
    set_network_owner(&mut server.app.world, entity, Some(next_peer)).unwrap();
    tick(&mut server, &mut client);
    let next_replica = client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(next_upstream, id)
        .unwrap()
        .unwrap();
    assert_ne!(replica, next_replica);
    assert_eq!(
        client
            .app
            .world
            .resource::<ReplicationBridgeSession>()
            .status()
            .local_client_id,
        Some(next_peer)
    );
    assert!(network_input_ack(&client.app.world, next_replica, script).is_none());
    // The server keeps no input progress across the reconnect, so a lower
    // step than the last session's is still taken.
    client.at_fixed_step(0);
    client.send(next_replica, true, |ctx| {
        Player::send_input(ctx, 31).unwrap()
    });
    tick(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 31);
    assert_eq!(
        network_input_ack(&client.app.world, next_replica, script)
            .unwrap()
            .sequence
            .0,
        0
    );
    stop(&client);
    stop(&server);
}

#[test]
fn malformed_script_traffic_closes_the_native_transport_peer() {
    let (mut server, mut client, _, upstream) = pair();
    client
        .app
        .world
        .resource::<NetworkSession>()
        .send_raw(
            upstream,
            acacia_net::core::message::MessageTypeId::from_path(
                "acacia::internal",
                "EcsReplicationBatch",
            ),
            acacia_net::core::channel::ChannelKind::ReliableOrdered,
            b"invalid script protocol",
        )
        .unwrap();
    tick(&mut server, &mut client);
    assert!(
        server
            .app
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty()
    );
    assert!(
        client
            .app
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty()
    );
    stop(&client);
    stop(&server);
}
