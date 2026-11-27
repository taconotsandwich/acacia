use std::collections::HashSet;

mod assets;
mod clock;
mod readiness;
mod rpc;
#[cfg(feature = "script-bridge")]
mod rpc_dispatch;
#[cfg(feature = "script-bridge")]
mod rpc_send;

use acacia_app::App;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::{ScriptMutationJournal, ScriptTypeMap};

use crate::core::net::ConnectionId;

use super::super::bridge::{
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
    MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS, ReplicationBridgeError, ReplicationBridgeRole,
    ReplicationBridgeSession,
};
use super::super::ecs_ir_server::{EcsIrServerEmission, EcsIrServerError};
use super::super::ecs_ir_wire::{
    EcsIrAck, EcsIrMessage, decode_ecs_ir_message, encode_ecs_ir_message,
};
use super::super::entity::{
    NetworkEntityMappings, NetworkEntityRegistry, NetworkEntityRegistryDomain,
};
use super::super::schema::{SchemaGeneration, ScriptReplicationSchema, ScriptSchemaAccept};
use super::disconnect::terminal_disconnect;
use super::emit::{
    disconnect_server_peer_failure, flush_pending_replies, handle_server_emission, retain_reply,
    send_or_retain_reply,
};
use super::lifecycle::reset_protocol_state;
use super::peers::{forget_peer, reconcile_peers};
use super::plugin::{ecs_ir_apply, ecs_ir_emit};
use super::state::{EcsIrRuntimeState, PendingReply, RuntimeResources, SessionIdentity};
use super::status::truncate_error;
use super::{
    EcsIrReplicationPlugin, EcsIrReplicationStatus, MAX_ECS_IR_RUNTIME_ERROR_BYTES,
    MAX_PENDING_ECS_IR_REPLIES_PER_PEER,
};

fn empty_metadata_app(role: ReplicationBridgeRole) -> App {
    let mut app = App::new();
    app.add_plugin(EcsIrReplicationPlugin);
    app.add_resource(FieldMapResource::new());
    app.add_resource(ScriptTypeMap::new());
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.transition(role, 1).unwrap();
    bridge.connect_peer(ConnectionId(7)).unwrap();
    drop(bridge);
    app
}

fn saturate_global_outbound(bridge: &ReplicationBridgeSession) {
    let peer_count = MAX_REPLICATION_BRIDGE_BATCHES / MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER;
    assert_eq!(
        peer_count * MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
        MAX_REPLICATION_BRIDGE_BATCHES
    );
    for offset in 0..peer_count {
        let peer = ConnectionId(100 + offset as u64);
        bridge.connect_peer(peer).unwrap();
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge.enqueue_outbound(peer, vec![0]).unwrap();
        }
    }
}

#[test]
fn runtime_plugin_is_idempotent_and_inert_without_script_metadata() {
    let mut app = App::new();
    app.add_plugin(EcsIrReplicationPlugin);
    app.add_plugin(EcsIrReplicationPlugin);

    assert!(
        app.world
            .get_resource::<ReplicationBridgeSession>()
            .is_some()
    );
    assert!(app.world.get_resource::<NetworkEntityMappings>().is_some());
    assert!(app.world.get_resource::<NetworkEntityRegistry>().is_some());
    assert!(
        !app.world
            .resource::<EcsIrReplicationStatus>()
            .catalog_ready()
    );
}

#[test]
fn bounded_error_snapshot_preserves_utf8_boundaries() {
    let message = "界".repeat(MAX_ECS_IR_RUNTIME_ERROR_BYTES);
    let truncated = truncate_error(&message);
    assert!(truncated.len() <= MAX_ECS_IR_RUNTIME_ERROR_BYTES);
    assert!(truncated.is_char_boundary(truncated.len()));
}

#[test]
fn protocol_reset_releases_only_the_authoritative_ecs_ir_registry_domain() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let entity = app.world.spawn();
    let registry = app.world.resource_mut::<NetworkEntityRegistry>();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
        .unwrap();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
        .unwrap();
    let stable_id = registry.id_for(entity).unwrap();
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();

    reset_protocol_state(
        &mut app.world,
        &mut resources.runtime,
        &mut resources.client,
        &mut resources.server,
    )
    .unwrap();

    let registry = app.world.resource::<NetworkEntityRegistry>();
    assert_eq!(registry.id_for(entity), Some(stable_id));
    assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, entity));
    assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, entity));
    drop(registry);
    resources.restore(&mut app.world);
}

#[test]
fn zero_ready_runtime_reconciles_registry_before_clearing_mutation_journal() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    ecs_ir_apply(&mut app.world);
    assert!(
        app.world
            .resource::<EcsIrRuntimeState>()
            .ready_peers()
            .is_empty()
    );
    let entity = app.world.spawn();
    app.world
        .resource_mut::<NetworkEntityRegistry>()
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
        .unwrap();
    app.world
        .resource_mut::<ScriptMutationJournal>()
        .force_full_resync();

    ecs_ir_emit(&mut app.world);

    assert!(
        !app.world
            .resource::<NetworkEntityRegistry>()
            .domain_contains(NetworkEntityRegistryDomain::EcsIr, entity)
    );
    assert!(app.world.resource::<ScriptMutationJournal>().is_empty());
}

#[test]
fn host_excludes_the_local_zero_peer_from_runtime_state() {
    let mut app = App::new();
    app.add_plugin(EcsIrReplicationPlugin);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.transition(ReplicationBridgeRole::Host, 1).unwrap();
    bridge.connect_peer(ConnectionId(0)).unwrap();
    drop(bridge);

    ecs_ir_apply(&mut app.world);

    let status = app.world.resource::<EcsIrReplicationStatus>();
    assert_eq!(status.role(), ReplicationBridgeRole::Host);
    assert_eq!(status.connected_peers(), 0);
}

#[test]
fn schema_acceptance_does_not_mark_initial_state_ready() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    ecs_ir_apply(&mut app.world);

    let bridge = app.world.resource::<ReplicationBridgeSession>();
    let length = bridge.next_outbound_len().unwrap().unwrap();
    let mut payload = vec![0_u8; length];
    let lease = bridge.lease_outbound_into(&mut payload).unwrap().unwrap();
    bridge.complete_outbound(lease.id, true).unwrap();
    let EcsIrMessage::SchemaOffer(offer) = decode_ecs_ir_message(&payload).unwrap() else {
        panic!("server did not emit a schema offer");
    };
    let acceptance = ScriptSchemaAccept::new(offer.generation(), offer.digest());
    let payload = encode_ecs_ir_message(&EcsIrMessage::SchemaAccept(acceptance)).unwrap();
    bridge.push_inbound(ConnectionId(7), &payload).unwrap();
    drop(bridge);

    ecs_ir_apply(&mut app.world);

    let status = app.world.resource::<EcsIrReplicationStatus>();
    assert_eq!(status.connected_peers(), 1);
    assert_eq!(status.ready_peers(), 0);
    assert_eq!(status.terminal_disconnects(), 0);
}

#[test]
fn wrong_role_message_requests_terminal_disconnect() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
    ecs_ir_apply(&mut app.world);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    let ack = EcsIrAck::new(std::num::NonZeroU64::MIN);
    let payload = encode_ecs_ir_message(&EcsIrMessage::Ack(ack)).unwrap();
    bridge.push_inbound(ConnectionId(7), &payload).unwrap();
    drop(bridge);

    ecs_ir_apply(&mut app.world);

    let bridge = app.world.resource::<ReplicationBridgeSession>();
    let lease = bridge
        .lease_disconnect_request()
        .unwrap()
        .expect("terminal disconnect was not retained");
    assert_eq!(lease.peer, ConnectionId(7));
    bridge.complete_disconnect_request(lease.id, true).unwrap();
    let status = app.world.resource::<EcsIrReplicationStatus>();
    assert_eq!(status.connected_peers(), 0);
    assert_eq!(status.terminal_disconnects(), 1);
}

#[test]
fn schema_offer_global_backpressure_retries_without_disconnect() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    {
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        saturate_global_outbound(&bridge);
    }

    ecs_ir_apply(&mut app.world);

    {
        let runtime = app.world.resource::<EcsIrRuntimeState>();
        assert!(!runtime.offers_sent.contains(&ConnectionId(7)));
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        assert!(bridge.lease_disconnect_request().unwrap().is_none());
        let mut payload = [0_u8; 1];
        let lease = bridge.lease_outbound_into(&mut payload).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
    }

    ecs_ir_apply(&mut app.world);

    assert!(
        app.world
            .resource::<EcsIrRuntimeState>()
            .offers_sent
            .contains(&ConnectionId(7))
    );
}

#[test]
fn schema_offer_peer_backpressure_disconnects_only_the_offender() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let offender = ConnectionId(7);
    let healthy = ConnectionId(8);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.connect_peer(healthy).unwrap();
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.enqueue_outbound(offender, vec![0]).unwrap();
    }
    drop(bridge);

    ecs_ir_apply(&mut app.world);

    let runtime = app.world.resource::<EcsIrRuntimeState>();
    assert_eq!(runtime.peers, HashSet::from([healthy]));
    assert!(runtime.offers_sent.contains(&healthy));
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    assert_eq!(bridge.peers(), vec![healthy]);
    let disconnect = bridge.lease_disconnect_request().unwrap().unwrap();
    assert_eq!(disconnect.peer, offender);
    assert_eq!(
        app.world
            .resource::<EcsIrReplicationStatus>()
            .terminal_disconnects(),
        1
    );
}

#[test]
fn schema_accept_global_backpressure_is_bounded_and_retried() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    saturate_global_outbound(&bridge);
    drop(bridge);
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    resources.runtime.session = Some(SessionIdentity {
        role: ReplicationBridgeRole::Client,
        generation: 1,
    });
    resources.runtime.peers.insert(ConnectionId(7));
    let schema = ScriptReplicationSchema::try_new(
        Vec::new(),
        acacia_scripting_core::ReferenceSchemaDigest::new(1),
    )
    .unwrap();
    let acceptance = ScriptSchemaAccept::new(SchemaGeneration::INITIAL, schema.digest());

    send_or_retain_reply(
        &mut resources,
        ConnectionId(7),
        PendingReply::SchemaAccept(acceptance),
    )
    .unwrap();

    assert_eq!(resources.runtime.pending_replies.len(), 1);
    assert!(
        resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .is_none()
    );
    let mut payload = [0_u8; 1];
    let lease = resources
        .bridge
        .lease_outbound_into(&mut payload)
        .unwrap()
        .unwrap();
    resources.bridge.complete_outbound(lease.id, true).unwrap();
    flush_pending_replies(&mut app.world, &mut resources);
    assert_eq!(resources.runtime.pending_replies.len(), 0);
    resources.restore(&mut app.world);
}

#[test]
fn failed_peer_cleanup_is_quarantined_and_retried() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    let peer = ConnectionId(7);
    resources.runtime.peers.insert(peer);
    let mappings = app
        .world
        .remove_resource::<NetworkEntityMappings>()
        .unwrap();

    let error = forget_peer(&mut app.world, &mut resources, peer).unwrap_err();

    assert!(error.contains("requires NetworkEntityMappings"));
    assert!(!resources.runtime.peers.contains(&peer));
    assert!(resources.runtime.cleanup_pending_peers.contains(&peer));

    app.world.insert_resource(mappings);
    forget_peer(&mut app.world, &mut resources, peer).unwrap();
    assert!(!resources.runtime.cleanup_pending_peers.contains(&peer));
    resources.restore(&mut app.world);
}

#[test]
fn aggregate_baseline_failure_disconnects_only_its_peer() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let healthy = ConnectionId(8);
    app.world
        .resource::<ReplicationBridgeSession>()
        .connect_peer(healthy)
        .unwrap();
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    let offender = ConnectionId(7);
    resources.runtime.peers.extend([offender, healthy]);
    let error = EcsIrServerError::AggregatePeerEntityBaselineLimit {
        peer: offender,
        projected: 2,
        limit: 1,
    };

    disconnect_server_peer_failure(&mut app.world, &mut resources, offender, &error);

    assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
    assert_eq!(resources.bridge.peers(), vec![healthy]);
    let disconnect = resources
        .bridge
        .lease_disconnect_request()
        .unwrap()
        .unwrap();
    assert_eq!(disconnect.peer, offender);
    resources.restore(&mut app.world);
}

#[test]
fn terminal_snapshot_peer_failure_disconnects_only_its_peer() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let healthy = ConnectionId(8);
    app.world
        .resource::<ReplicationBridgeSession>()
        .connect_peer(healthy)
        .unwrap();
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    let offender = ConnectionId(7);
    resources.runtime.peers.extend([offender, healthy]);
    let error = EcsIrServerError::PeerBridge {
        peer: offender,
        source: ReplicationBridgeError::DisconnectPending,
    };

    disconnect_server_peer_failure(&mut app.world, &mut resources, offender, &error);

    assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
    assert_eq!(resources.bridge.peers(), vec![healthy]);
    let disconnect = resources
        .bridge
        .lease_disconnect_request()
        .unwrap()
        .unwrap();
    assert_eq!(disconnect.peer, offender);
    resources.restore(&mut app.world);
}

#[test]
fn global_snapshot_backpressure_still_processes_prior_terminal_failures() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let offender = ConnectionId(7);
    let healthy = ConnectionId(8);
    app.world
        .resource::<ReplicationBridgeSession>()
        .connect_peer(healthy)
        .unwrap();
    app.world
        .resource_mut::<ScriptMutationJournal>()
        .force_full_resync();
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    resources.runtime.peers.extend([offender, healthy]);
    let emission = EcsIrServerEmission::backpressured_failure_for_test(
        vec![offender, healthy],
        offender,
        EcsIrServerError::SequenceExhausted,
        ReplicationBridgeError::QueueCapacity,
    );

    handle_server_emission(&mut app.world, &mut resources, &emission);

    assert!(!resources.runtime.peers.contains(&offender));
    assert!(resources.runtime.peers.contains(&healthy));
    assert_eq!(resources.bridge.peers(), vec![healthy]);
    assert!(!app.world.resource::<ScriptMutationJournal>().is_empty());
    let disconnect = resources
        .bridge
        .lease_disconnect_request()
        .unwrap()
        .unwrap();
    assert_eq!(disconnect.peer, offender);
    resources.restore(&mut app.world);
}

#[test]
fn exhausted_disconnect_queue_quarantines_then_retries_terminal_peer() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let offender = ConnectionId(7);
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    resources.runtime.peers.insert(offender);
    for offset in 0..MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS {
        let peer = ConnectionId(100 + offset as u64);
        resources.bridge.connect_peer(peer).unwrap();
        resources.bridge.request_disconnect(peer).unwrap();
    }

    terminal_disconnect(
        &mut app.world,
        &mut resources,
        offender,
        "terminal snapshot failure".to_owned(),
    );

    assert!(!resources.runtime.peers.contains(&offender));
    assert!(resources.runtime.cleanup_pending_peers.contains(&offender));
    assert!(resources.bridge.peers().contains(&offender));

    let completed = resources
        .bridge
        .lease_disconnect_request()
        .unwrap()
        .unwrap();
    resources
        .bridge
        .complete_disconnect_request(completed.id, true)
        .unwrap();
    reconcile_peers(&mut app.world, &mut resources);

    assert!(!resources.runtime.cleanup_pending_peers.contains(&offender));
    assert!(!resources.bridge.peers().contains(&offender));
    resources.restore(&mut app.world);
}

#[test]
fn pending_reply_peer_backpressure_disconnects_only_the_offender() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let blocked = ConnectionId(7);
    let healthy = ConnectionId(8);
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.connect_peer(healthy).unwrap();
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.enqueue_outbound(blocked, vec![0]).unwrap();
    }
    drop(bridge);

    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    resources.runtime.session = Some(SessionIdentity {
        role: ReplicationBridgeRole::Server,
        generation: 1,
    });
    resources.runtime.peers.extend([blocked, healthy]);
    let first = EcsIrAck::new(std::num::NonZeroU64::MIN);
    let second = EcsIrAck::new(std::num::NonZeroU64::new(2).unwrap());
    retain_reply(&mut resources.runtime, blocked, PendingReply::Ack(first)).unwrap();
    retain_reply(&mut resources.runtime, blocked, PendingReply::Ack(second)).unwrap();
    retain_reply(&mut resources.runtime, healthy, PendingReply::Ack(first)).unwrap();

    flush_pending_replies(&mut app.world, &mut resources);

    assert_eq!(resources.runtime.pending_replies.len(), 0);
    assert_eq!(resources.runtime.pending_replies.peer_len(blocked), 0);
    assert_eq!(resources.runtime.pending_replies.peer_len(healthy), 0);
    assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
    assert_eq!(resources.bridge.status().outbound_batches, 1);
    let disconnect = resources
        .bridge
        .lease_disconnect_request()
        .unwrap()
        .unwrap();
    assert_eq!(disconnect.peer, blocked);
    assert_eq!(resources.status.terminal_disconnects(), 1);
    resources.restore(&mut app.world);
}

#[test]
fn pending_reply_per_peer_limit_preserves_capacity_for_other_peers() {
    let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut resources = RuntimeResources::take(&mut app.world).unwrap();
    let blocked = ConnectionId(7);
    let healthy = ConnectionId(8);
    let ack = PendingReply::Ack(EcsIrAck::new(std::num::NonZeroU64::MIN));
    for _ in 0..MAX_PENDING_ECS_IR_REPLIES_PER_PEER {
        retain_reply(&mut resources.runtime, blocked, ack).unwrap();
    }

    let error = retain_reply(&mut resources.runtime, blocked, ack).unwrap_err();
    assert!(error.contains("for peer"));
    retain_reply(&mut resources.runtime, healthy, ack).unwrap();
    assert_eq!(
        resources.runtime.pending_replies.len(),
        MAX_PENDING_ECS_IR_REPLIES_PER_PEER + 1
    );
    resources.restore(&mut app.world);
}

#[test]
fn inbound_network_phases_see_the_current_script_clock_in_either_plugin_order() {
    use acacia_core::Resource;
    use acacia_ecs::Phase;
    use acacia_script_time::time::{TimeResource, install_script_time};
    use std::time::Duration;
    #[derive(Default)]
    struct Observed(Vec<(u64, f64)>);
    impl Resource for Observed {}
    for clock_first in [false, true] {
        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_resource(Observed::default());
        if clock_first {
            install_script_time(&mut app);
        }
        app.add_plugin(EcsIrReplicationPlugin);
        for set in ["net_drain", "script_network_pump", super::ECS_IR_APPLY_SET] {
            app.add_exclusive_system_to_set(
                Phase::EarlyUpdate,
                set,
                |world: &mut acacia_ecs::World| {
                    let time = *world.resource::<TimeResource>();
                    world
                        .resource_mut::<Observed>()
                        .0
                        .push((time.frame_count, time.elapsed));
                },
            );
        }
        if !clock_first {
            install_script_time(&mut app);
        }
        app.world
            .resource_mut::<acacia_app::Time>()
            .advance_before_schedule(Duration::from_millis(125));
        app.update();
        app.world
            .resource_mut::<acacia_app::Time>()
            .advance_before_schedule(Duration::from_millis(125));
        app.update();
        assert_eq!(
            app.world.resource::<Observed>().0,
            [
                (1, 0.125),
                (1, 0.125),
                (1, 0.125),
                (2, 0.25),
                (2, 0.25),
                (2, 0.25),
            ]
        );
    }
}
