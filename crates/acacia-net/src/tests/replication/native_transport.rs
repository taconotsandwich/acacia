use std::net::SocketAddr;

use super::*;
use crate::core::net::ConnectionId;
use crate::core::plugin::NetPlugin;
use crate::core::transport::loopback::LoopbackFabric;
use crate::engine::loopback_transport;
use crate::replication::ReplicationPlugin;

const SERVER: &str = "127.0.0.1:7301";
const CLIENT: &str = "127.0.0.1:7302";

fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn side(fabric: &LoopbackFabric, local: &str) -> App {
    let mut app = App::new();
    app.add_plugin(ReplicationPlugin);
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric.clone(), address(local)))
            .same_thread(),
    );
    app
}

fn step(app: &mut App, outbound: bool) -> Result<(), NetError> {
    let mut transport = app.world.remove_resource::<NativeReplicationTransport>().unwrap();
    let result = transport.step(
        &app.world.resource::<NetSession>(),
        &app.world.resource::<ReplicationBridgeSession>(),
        outbound,
    );
    app.world.insert_resource(transport);
    result
}

#[test]
fn a_client_whose_link_ended_waits_for_its_session_to_hear_of_it() {
    let fabric = LoopbackFabric::new();
    let mut server = side(&fabric, SERVER);
    let mut client = side(&fabric, CLIENT);
    server
        .world
        .resource::<NetSession>()
        .start_server(address(SERVER))
        .unwrap();
    server.update();
    client
        .world
        .resource::<NetSession>()
        .start_client(address(SERVER))
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let upstream: Vec<ConnectionId> = client.world.resource::<NetSession>().connections();
    assert_eq!(upstream.len(), 1);
    assert_eq!(client.world.resource::<ReplicationBridgeSession>().peers(), upstream);

    client
        .world
        .resource::<NetSession>()
        .runtime
        .clear_authoritative_client_id_for_test();
    assert_eq!(
        client.world.resource::<NetSession>().status().state,
        SessionState::Running
    );
    client
        .world
        .resource::<ReplicationBridgeSession>()
        .enqueue_outbound(upstream[0], vec![1, 2, 3])
        .unwrap();

    step(&mut client, false).expect("the end of a link is no error of the inbound step");
    step(&mut client, true).expect("the end of a link is no error of the outbound step");
    let bridge = client.world.resource::<ReplicationBridgeSession>();
    assert_eq!(
        bridge.peers(),
        upstream,
        "the peer leaves with the session's own disconnect"
    );
    assert_eq!(
        bridge.next_outbound_len().unwrap(),
        Some(3),
        "nothing is sent on an ended link"
    );
    drop(bridge);

    server.world.resource::<NetSession>().stop().unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = client.world.resource::<ReplicationBridgeSession>().status();
    assert_eq!(status.role, SessionRole::Offline);
    assert!(client.world.resource::<ReplicationBridgeSession>().peers().is_empty());
}
