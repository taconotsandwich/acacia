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
    app.world
        .resource::<EcsIrReplicationStatus>()
        .peer_ready(ConnectionId(7))
}

#[test]
fn empty_world_completes_readiness_and_disconnect_resets_it() {
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    ecs_ir_apply(&mut server.world);
    transfer(&server, &client);
    ecs_ir_apply(&mut client.world);
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    assert!(!ready(&server));
    assert!(!ready(&client));
    ecs_ir_emit(&mut server.world);
    transfer(&server, &client);
    ecs_ir_apply(&mut client.world);
    assert!(!ready(&client));
    ecs_ir_emit(&mut client.world);
    assert!(ready(&client));
    assert!(!ready(&server));
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    assert!(ready(&server));
    #[cfg(feature = "ffi")]
    assert_eq!(ffi_ready(&mut server), 1);
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .disconnect_peer(ConnectionId(7));
    #[cfg(feature = "ffi")]
    assert_eq!(ffi_ready(&mut server), 0);
    ecs_ir_apply(&mut server.world);
    assert!(!ready(&server));
    assert_eq!(
        server
            .world
            .resource::<EcsIrReplicationStatus>()
            .connected_peers(),
        0
    );
}

#[cfg(feature = "ffi")]
fn ffi_ready(app: &mut App) -> u8 {
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    struct Binding;
    impl Drop for Binding {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }
    set_world_ptr(&mut app.world);
    let _binding = Binding;
    crate::ffi::acacia_net_peer_ready(7)
}

#[test]
fn readiness_retries_after_backpressure_and_waits_for_reserved_references() {
    use crate::replication::{InboundEntityDomain, NetworkEntityId};
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    ecs_ir_apply(&mut server.world);
    transfer(&server, &client);
    ecs_ir_apply(&mut client.world);
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    ecs_ir_emit(&mut server.world);
    transfer(&server, &client);
    ecs_ir_apply(&mut client.world);
    let reserved = client.world.spawn();
    let id = NetworkEntityId::new(17).unwrap();
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(ConnectionId(7), id, reserved, InboundEntityDomain::EcsIr)
        .unwrap();
    ecs_ir_emit(&mut client.world);
    assert!(!ready(&client));
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .hydrate_reserved(ConnectionId(7), id, InboundEntityDomain::EcsIr)
        .unwrap();
    saturate_global_outbound(&client.world.resource::<ReplicationBridgeSession>());
    ecs_ir_emit(&mut client.world);
    assert!(!ready(&client));
    let bridge = client.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
    }
    drop(bridge);
    ecs_ir_emit(&mut client.world);
    assert!(ready(&client));
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    assert!(ready(&server));
}

#[test]
fn unsolicited_ready_is_rejected_before_schema_or_state_delivery() {
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    ecs_ir_apply(&mut server.world);
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(
            ConnectionId(7),
            &encode_ecs_ir_message(&EcsIrMessage::InitialStateReady(None)).unwrap(),
        )
        .unwrap();
    ecs_ir_apply(&mut server.world);
    assert!(!ready(&server));
    assert_eq!(
        server
            .world
            .resource::<EcsIrReplicationStatus>()
            .terminal_disconnects(),
        1
    );
}

#[test]
fn completion_sequence_must_match_the_applied_snapshot() {
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    ecs_ir_apply(&mut server.world);
    transfer(&server, &client);
    ecs_ir_apply(&mut client.world);
    client
        .world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(
            ConnectionId(7),
            &encode_ecs_ir_message(&EcsIrMessage::InitialStateComplete(Some(
                std::num::NonZeroU64::MIN,
            )))
            .unwrap(),
        )
        .unwrap();
    ecs_ir_apply(&mut client.world);
    assert!(!ready(&client));
    assert_eq!(
        client
            .world
            .resource::<EcsIrReplicationStatus>()
            .terminal_disconnects(),
        1
    );
}
