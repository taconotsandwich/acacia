use super::*;

pub(super) fn transfer(source: &App, target: &App) {
    let source = source.world.resource::<ReplicationBridgeSession>();
    let target = target.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = source.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = source.lease_outbound_into(&mut bytes).unwrap().unwrap();
        target.push_inbound(lease.peer, &bytes).unwrap();
        source.complete_outbound(lease.id, true).unwrap();
    }
}

fn ready(app: &App) -> bool {
    app.world.resource::<ReplicationStatus>().peer_ready(ConnectionId(7))
}

#[test]
fn empty_world_completes_readiness_and_disconnect_resets_it() {
    let mut server = empty_metadata_app(SessionRole::Server);
    let mut client = empty_metadata_app(SessionRole::Client);
    replication_apply(&mut server.world);
    transfer(&server, &client);
    replication_apply(&mut client.world);
    transfer(&client, &server);
    replication_apply(&mut server.world);
    assert!(!ready(&server));
    assert!(!ready(&client));
    replication_emit(&mut server.world);
    transfer(&server, &client);
    replication_apply(&mut client.world);
    assert!(!ready(&client));
    replication_emit(&mut client.world);
    assert!(ready(&client));
    assert!(!ready(&server));
    transfer(&client, &server);
    replication_apply(&mut server.world);
    assert!(ready(&server));
    #[cfg(feature = "script-bridge")]
    assert!(crate::engine::replication_peer_ready(&server.world, ConnectionId(7)));
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .disconnect_peer(ConnectionId(7));
    #[cfg(feature = "script-bridge")]
    assert!(!crate::engine::replication_peer_ready(&server.world, ConnectionId(7)));
    replication_apply(&mut server.world);
    assert!(!ready(&server));
    assert_eq!(server.world.resource::<ReplicationStatus>().connected_peers(), 0);
}

#[test]
fn readiness_retries_after_backpressure_and_waits_for_reserved_references() {
    use crate::replication::NetworkEntityId;
    let mut server = empty_metadata_app(SessionRole::Server);
    let mut client = empty_metadata_app(SessionRole::Client);
    replication_apply(&mut server.world);
    transfer(&server, &client);
    replication_apply(&mut client.world);
    transfer(&client, &server);
    replication_apply(&mut server.world);
    replication_emit(&mut server.world);
    transfer(&server, &client);
    replication_apply(&mut client.world);
    let reserved = client.world.spawn();
    let id = NetworkEntityId::new(17).unwrap();
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(ConnectionId(7), id, reserved)
        .unwrap();
    replication_emit(&mut client.world);
    assert!(!ready(&client));
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .hydrate_reserved(ConnectionId(7), id);
    saturate_global_outbound(&client.world.resource::<ReplicationBridgeSession>());
    replication_emit(&mut client.world);
    assert!(!ready(&client));
    let bridge = client.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
    }
    drop(bridge);
    replication_emit(&mut client.world);
    assert!(ready(&client));
    transfer(&client, &server);
    replication_apply(&mut server.world);
    assert!(ready(&server));
}

#[test]
fn unsolicited_ready_is_rejected_before_schema_or_state_delivery() {
    let mut server = empty_metadata_app(SessionRole::Server);
    replication_apply(&mut server.world);
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(
            ConnectionId(7),
            &encode_replication_message(&ReplicationMessage::InitialStateReady(None)).unwrap(),
        )
        .unwrap();
    replication_apply(&mut server.world);
    assert!(!ready(&server));
    assert_eq!(server.world.resource::<ReplicationStatus>().terminal_disconnects(), 1);
}

#[test]
fn completion_sequence_must_match_the_applied_snapshot() {
    let mut server = empty_metadata_app(SessionRole::Server);
    let mut client = empty_metadata_app(SessionRole::Client);
    replication_apply(&mut server.world);
    transfer(&server, &client);
    replication_apply(&mut client.world);
    client
        .world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(
            ConnectionId(7),
            &encode_replication_message(&ReplicationMessage::InitialStateComplete(Some(
                std::num::NonZeroU64::MIN,
            )))
            .unwrap(),
        )
        .unwrap();
    replication_apply(&mut client.world);
    assert!(!ready(&client));
    assert_eq!(client.world.resource::<ReplicationStatus>().terminal_disconnects(), 1);
}
