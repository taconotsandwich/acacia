use acacia_core::Vector3;
use std::net::SocketAddr;
use std::time::Duration;

use super::*;
use crate::core::net::ConnectionId;
use crate::core::plugin::NetPlugin;
use crate::core::transport::loopback::LoopbackFabric;
use crate::engine::loopback_transport;
use crate::interest::{InterestConfig, InterestPlugin, InterestTracker, NetworkInterest, NetworkVisibility};
use crate::replication::{ReplicationPlugin, set_network_owner};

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
        .start_authority_at(SessionRole::Server, address(SERVER), None)
        .unwrap();
    server.update();
    client
        .world
        .resource::<NetSession>()
        .start_client_at(address(SERVER), None)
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

fn bridge_status(app: &App) -> (SessionRole, u64) {
    let status = app.world.resource::<ReplicationBridgeSession>().status();
    (status.role, status.generation)
}

type Start = fn(&NetSession) -> Result<(), NetError>;

#[test]
fn a_script_has_the_authority_of_a_session_in_the_frame_it_starts() {
    let starts: [(SessionRole, Start); 4] = [
        (SessionRole::Server, |net| {
            net.start_authority_at(SessionRole::Server, address(SERVER), None)
        }),
        (SessionRole::Host, |net| {
            net.start_authority_at(SessionRole::Host, address(SERVER), None)
        }),
        (SessionRole::Server, |net| {
            net.start_authority_at_and_wait(SessionRole::Server, address(SERVER), None, Duration::from_secs(1))
        }),
        (SessionRole::Host, |net| {
            let transport = loopback_transport(LoopbackFabric::new(), address(SERVER));
            net.start_authority_at_and_wait(
                SessionRole::Host,
                address(SERVER),
                Some(transport),
                Duration::from_secs(1),
            )
        }),
    ];
    for (role, start) in starts {
        let mut app = side(&LoopbackFabric::new(), SERVER);
        app.add_plugin(InterestPlugin::new(InterestTracker::new(InterestConfig::default())));
        app.update();
        let entity = app.world.spawn();
        app.world
            .track(entity, Vector3::ZERO, NetworkVisibility::Always)
            .expect_err("no session has authority yet");

        start(&app.world.resource::<NetSession>()).unwrap();

        let started = bridge_status(&app);
        assert_eq!(started.0, role);
        app.world
            .track(entity, Vector3::ZERO, NetworkVisibility::Always)
            .expect("the session has authority at once");
        set_network_owner(&mut app.world, entity, None).expect("the session can give owners at once");
        app.update();
        app.update();
        assert_eq!(bridge_status(&app), started, "the transport follows the same start");
    }
}

#[test]
fn a_client_has_its_role_but_no_authority_in_the_frame_it_starts() {
    let mut app = side(&LoopbackFabric::new(), CLIENT);
    app.add_plugin(InterestPlugin::new(InterestTracker::new(InterestConfig::default())));
    let entity = app.world.spawn();

    app.world
        .resource::<NetSession>()
        .start_client_at(address(SERVER), None)
        .unwrap();

    assert_eq!(bridge_status(&app).0, SessionRole::Client);
    app.world
        .track(entity, Vector3::ZERO, NetworkVisibility::Always)
        .expect_err("a client has no authority");
}

#[test]
fn a_refused_start_leaves_the_bridge_offline() {
    let mut app = App::new();
    app.add_plugin(ReplicationPlugin);
    app.add_plugin(NetPlugin::new().same_thread());
    let before = bridge_status(&app);

    app.world
        .resource::<NetSession>()
        .start_authority_at_and_wait(SessionRole::Server, address(SERVER), None, Duration::from_secs(1))
        .expect_err("no transport is configured");

    assert_eq!(before.0, SessionRole::Offline);
    assert_eq!(bridge_status(&app), before);
}

#[test]
fn a_session_started_again_in_one_frame_drops_what_the_last_one_left() {
    let mut app = side(&LoopbackFabric::new(), SERVER);
    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, address(SERVER), None)
        .unwrap();
    app.update();
    let first = bridge_status(&app);
    let entry = (ConnectionId(7), ChannelKind::ReliableOrdered, vec![1]);
    app.world
        .resource::<NativeReplicationTransport>()
        .link
        .lock()
        .unwrap()
        .pending = Some(entry);

    let net = app.world.resource::<NetSession>();
    net.stop_and_wait(Duration::from_secs(1)).unwrap();
    net.start_authority_at(SessionRole::Host, address(SERVER), None)
        .unwrap();
    drop(net);

    assert_eq!(bridge_status(&app), (SessionRole::Host, first.1 + 1));
    let transport = app.world.resource::<NativeReplicationTransport>();
    assert!(transport.link.lock().unwrap().pending.is_none());
}

#[test]
fn a_session_does_not_take_a_bridge_that_something_else_drives() {
    let mut app = side(&LoopbackFabric::new(), SERVER);
    app.world
        .resource::<ReplicationBridgeSession>()
        .restart(SessionRole::Client)
        .unwrap();
    let driven = bridge_status(&app);

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, address(SERVER), None)
        .unwrap();
    assert_eq!(bridge_status(&app), driven);

    app.update();
    assert_eq!(bridge_status(&app), driven);
    assert!(!app.world.resource::<NetSession>().is_server());
}
