use super::readiness::transfer;
use super::*;
use crate::authority::NetworkOwner;
use crate::replication::NetworkEntityId;
use crate::rpc::{
    ScriptRpcCall, ScriptRpcDirection, ScriptRpcInbox, ScriptRpcMethod, queue_script_rpc,
};

fn replicated_pair() -> (App, App, acacia_core::Entity, NetworkEntityId) {
    use acacia_script_fields::field_map::{
        DYNAMIC_TAG_I32, FieldBlobEntry, FieldEntry, ReplicationPolicy,
        canonical_network_schema_id, canonical_script_layout_fingerprint,
    };
    use {
        acacia_script_fields::GCHandle,
        acacia_scripting_core::{
            CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId,
        },
    };
    let (mut server, mut client) = pair_with_direction(ScriptRpcDirection::Client);
    let mut entry = FieldBlobEntry {
        type_id: 2,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            type_tag: DYNAMIC_TAG_I32,
            replication: ReplicationPolicy::replicated(false, false),
            ecs_offset: 0,
            name: "Health".into(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    };
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
    for app in [&mut server, &mut client] {
        app.world
            .insert_resource(FieldMapResource::from_entries(vec![entry.clone()]));
        let types = app.world.resource_mut::<ScriptTypeMap>();
        types.register(
            ScriptTypeId(2),
            "Game.Health".into(),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        types.register_field_blob(ScriptTypeId(2), 4, 4, 4);
        register(app, ScriptRpcDirection::Client);
    }
    pump(&mut server, &mut client);
    let (entity, id) = target(&mut server, 7);
    let bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    server
        .world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            ScriptTypeId(2),
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(9), bits, CallbackMask::NONE),
                vec![0; 4],
            ),
            4,
        )
        .unwrap();
    (server, client, entity, id)
}

fn drain_messages(app: &App) -> Vec<EcsIrMessage> {
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    let mut messages = Vec::new();
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        if bytes != [0] {
            messages.push(decode_ecs_ir_message(&bytes).unwrap());
        }
        bridge.complete_outbound(lease.id, true).unwrap();
    }
    messages
}

#[test]
fn entity_rpc_waits_for_backpressured_spawn_and_preserves_call_order() {
    use crate::rpc::RpcTarget;
    let (mut server, _client, entity, id) = replicated_pair();
    saturate_global_outbound(&server.world.resource::<ReplicationBridgeSession>());
    ecs_ir_emit(&mut server.world);
    queue_script_rpc(
        &mut server.world,
        entity,
        1,
        Some(RpcTarget::Single(ConnectionId(7))),
        &[1],
    )
    .unwrap();
    queue_script_rpc(
        &mut server.world,
        entity,
        1,
        Some(RpcTarget::Single(ConnectionId(7))),
        &[2],
    )
    .unwrap();
    crate::rpc::entity_send::flush_script_rpcs(&mut server.world);
    assert!(drain_messages(&server).is_empty());
    ecs_ir_emit(&mut server.world);
    let messages = drain_messages(&server);
    assert!(matches!(messages.first(), Some(EcsIrMessage::Snapshot(_))));
    let calls = messages
        .iter()
        .filter_map(|message| match message {
            EcsIrMessage::Rpc(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].entity(), id);
    assert_eq!(calls[0].payload(), [1]);
    assert_eq!(calls[1].payload(), [2]);
    assert!(calls[0].sequence() < calls[1].sequence());
}

#[cfg(feature = "interest")]
#[test]
fn entity_rpc_explicit_target_outside_interest_is_rejected() {
    let (mut server, _, entity, _) = replicated_pair();
    server
        .world
        .insert_resource(crate::interest::InterestTracker::new(
            crate::interest::InterestConfig::default(),
        ));
    assert_eq!(
        queue_script_rpc(
            &mut server.world,
            entity,
            1,
            Some(crate::rpc::RpcTarget::Single(ConnectionId(7))),
            &[]
        ),
        Err(crate::rpc::ScriptRpcError::EntityNotVisible)
    );
}

fn register(app: &mut App, direction: ScriptRpcDirection) {
    use acacia_script_fields::field_map::{FieldBlobEntry, seal_script_layout_fingerprint};
    use acacia_scripting_core::{CallbackMask, ScriptTypeId};
    if app
        .world
        .resource::<FieldMapResource>()
        .get_by_id(2)
        .is_none()
    {
        let entry = seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: 2,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .unwrap();
        app.world.resource_mut::<ScriptTypeMap>().register(
            ScriptTypeId(2),
            "Game.RpcOnly".into(),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        app.world
            .insert_resource(FieldMapResource::from_entries(vec![entry]));
    }
    app.world
        .resource_mut::<ScriptRpcInbox>()
        .register(ScriptRpcMethod {
            id: 1,
            script_type: 2,
            signature: 3,
            direction,
            require_owner: direction == ScriptRpcDirection::Server,
            predict: false,
        })
        .unwrap();
}

pub(super) fn pair() -> (App, App) {
    pair_with_direction(ScriptRpcDirection::Server)
}

fn pair_with_direction(direction: ScriptRpcDirection) -> (App, App) {
    let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    register(&mut server, direction);
    register(&mut client, direction);
    pump(&mut server, &mut client);
    (server, client)
}

fn pump(server: &mut App, client: &mut App) {
    for _ in 0..4 {
        ecs_ir_apply(&mut server.world);
        ecs_ir_emit(&mut server.world);
        transfer(server, client);
        ecs_ir_apply(&mut client.world);
        ecs_ir_emit(&mut client.world);
        transfer(client, server);
    }
    assert!(
        server
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(ConnectionId(7)),
        "{:?}",
        server.world.resource::<EcsIrReplicationStatus>()
    );
    assert!(
        client
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(ConnectionId(7))
    );
}

/// Put the app in fixed step `step`, the step its sends take as input tick.
/// An app without a fixed step schedule keeps its step count in its clock.
pub(super) fn at_fixed_step(app: &mut App, step: u64) {
    use acacia_script_time::time::TimeResource;
    if let Some(fixed) = app.world.get_resource_mut::<acacia_ecs::FixedTimestep>() {
        fixed.tick_count = step;
        return;
    }
    if app.world.get_resource::<TimeResource>().is_none() {
        app.world.insert_resource(TimeResource::default());
    }
    app.world.resource_mut::<TimeResource>().fixed_tick_count = step;
}

pub(super) fn target(app: &mut App, owner: u64) -> (acacia_core::Entity, NetworkEntityId) {
    let entity = app.world.spawn();
    app.world
        .add_component(entity, NetworkOwner(ConnectionId(owner)));
    let registry = app.world.resource_mut::<NetworkEntityRegistry>();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
        .unwrap();
    (entity, registry.id_for(entity).unwrap())
}

#[test]
fn entity_rpc_travels_through_the_ready_world_session_and_replay_is_rejected() {
    let (mut server, mut client) = pair();
    let (server_entity, server_id) = target(&mut server, 7);
    let (client_entity, client_id) = target(&mut client, 7);
    assert_eq!(server_id, client_id);
    // The input tick is the low 32 bits of the fixed step count.
    at_fixed_step(&mut client, (1 << 32) + 42);
    queue_script_rpc(&mut client.world, client_entity, 1, None, &[8, 9]).unwrap();
    ecs_ir_emit(&mut client.world);
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    let call = crate::rpc::take_script_rpc(&mut server.world).unwrap();
    assert_eq!(call.context.entity, server_entity);
    assert_eq!(call.context.network_entity, server_id);
    assert_eq!(call.context.sender, ConnectionId(7));
    assert_eq!(call.context.input_tick, 42);
    assert_eq!(call.payload, [8, 9]);
    let replay = ScriptRpcCall::new(server_id, 1, call.context.sequence, 42, vec![8, 9]).unwrap();
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .push_inbound(
            ConnectionId(7),
            &encode_ecs_ir_message(&EcsIrMessage::Rpc(replay)).unwrap(),
        )
        .unwrap();
    ecs_ir_apply(&mut server.world);
    assert!(
        server
            .world
            .resource_mut::<ScriptRpcInbox>()
            .pop()
            .is_none()
    );
    assert_eq!(
        server
            .world
            .resource::<EcsIrReplicationStatus>()
            .terminal_disconnects(),
        1
    );
}

#[test]
fn entity_rpc_dispatch_rechecks_owner_lifetime_and_session() {
    for change in [0, 1, 2, 3] {
        let (mut server, mut client) = pair();
        let (server_entity, _) = target(&mut server, 7);
        let (client_entity, _) = target(&mut client, 7);
        queue_script_rpc(&mut client.world, client_entity, 1, None, &[]).unwrap();
        ecs_ir_emit(&mut client.world);
        transfer(&client, &server);
        ecs_ir_apply(&mut server.world);
        match change {
            0 => {
                server
                    .world
                    .add_component(server_entity, NetworkOwner(ConnectionId(9)));
            }
            1 => {
                server.world.despawn(server_entity);
            }
            2 => {
                server
                    .world
                    .resource::<ReplicationBridgeSession>()
                    .transition(ReplicationBridgeRole::Server, 2)
                    .unwrap();
            }
            _ => {
                server
                    .world
                    .resource::<ReplicationBridgeSession>()
                    .disconnect_peer(ConnectionId(7));
            }
        }
        assert!(crate::rpc::take_script_rpc(&mut server.world).is_none());
    }
}

#[test]
fn entity_rpc_send_reports_unready_recipient_without_queuing() {
    let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
    register(&mut client, ScriptRpcDirection::Server);
    let (entity, _) = target(&mut client, 7);
    assert_eq!(
        queue_script_rpc(&mut client.world, entity, 1, None, &[]),
        Err(crate::rpc::ScriptRpcError::PeerNotReady)
    );
}

#[test]
fn entity_rpc_contract_mismatch_prevents_peer_readiness() {
    for mismatch in 0..5 {
        let mut server = empty_metadata_app(ReplicationBridgeRole::Server);
        let mut client = empty_metadata_app(ReplicationBridgeRole::Client);
        register(&mut server, ScriptRpcDirection::Server);
        register(&mut client, ScriptRpcDirection::Server);
        client.world.insert_resource(ScriptRpcInbox::default());
        let mut method = ScriptRpcMethod {
            id: 1,
            script_type: 2,
            signature: 3,
            direction: ScriptRpcDirection::Server,
            require_owner: true,
            predict: false,
        };
        match mismatch {
            0 => method.signature = 4,
            1 => method.script_type = 4,
            2 => method.id = 4,
            3 => method.require_owner = false,
            _ => {
                method.direction = ScriptRpcDirection::Client;
                method.require_owner = false;
            }
        }
        client
            .world
            .resource_mut::<ScriptRpcInbox>()
            .register(method)
            .unwrap();
        ecs_ir_apply(&mut server.world);
        transfer(&server, &client);
        ecs_ir_apply(&mut client.world);
        assert!(
            !client
                .world
                .resource::<EcsIrReplicationStatus>()
                .peer_ready(ConnectionId(7))
        );
        assert_eq!(
            client
                .world
                .resource::<EcsIrReplicationStatus>()
                .terminal_disconnects(),
            1
        );
    }
}

#[test]
fn entity_rpc_registration_change_restarts_handshake_and_discards_pending_calls() {
    let (mut server, mut client) = pair();
    let (_, _) = target(&mut server, 7);
    let (entity, _) = target(&mut client, 7);
    queue_script_rpc(&mut client.world, entity, 1, None, &[]).unwrap();
    ecs_ir_emit(&mut client.world);
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    server
        .world
        .resource_mut::<ScriptRpcInbox>()
        .register(ScriptRpcMethod {
            id: 4,
            script_type: 2,
            signature: 3,
            direction: ScriptRpcDirection::Server,
            require_owner: true,
            predict: false,
        })
        .unwrap();
    ecs_ir_apply(&mut server.world);
    assert!(
        !server
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(ConnectionId(7))
    );
    assert!(crate::rpc::take_script_rpc(&mut server.world).is_none());
}

#[test]
fn entity_rpc_cannot_bypass_readiness_or_ownership() {
    for before_ready in [true, false] {
        let mut server = if before_ready {
            let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
            register(&mut app, ScriptRpcDirection::Server);
            ecs_ir_apply(&mut app.world);
            app
        } else {
            pair().0
        };
        let (_, id) = target(&mut server, 9);
        let call = ScriptRpcCall::new(id, 1, 1, 42, vec![]).unwrap();
        server
            .world
            .resource::<ReplicationBridgeSession>()
            .push_inbound(
                ConnectionId(7),
                &encode_ecs_ir_message(&EcsIrMessage::Rpc(call)).unwrap(),
            )
            .unwrap();
        ecs_ir_apply(&mut server.world);
        assert!(
            server
                .world
                .resource_mut::<ScriptRpcInbox>()
                .pop()
                .is_none()
        );
        assert_eq!(
            server
                .world
                .resource::<EcsIrReplicationStatus>()
                .terminal_disconnects(),
            1
        );
    }
}
