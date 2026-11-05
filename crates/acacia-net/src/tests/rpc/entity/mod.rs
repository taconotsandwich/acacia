use super::*;

fn inbox() -> ScriptRpcInbox {
    let mut inbox = ScriptRpcInbox::default();
    inbox
        .register(ScriptRpcMethod {
            id: 1,
            script_type: 2,
            signature: 3,
            direction: ScriptRpcDirection::Server,
            require_owner: true,
            predict: false,
        })
        .unwrap();
    inbox.synchronize(1, &[ConnectionId(1), ConnectionId(2)]);
    inbox
}

fn call(sequence: u64) -> ScriptRpcCall {
    ScriptRpcCall::new(
        NetworkEntityId::new(u64::MAX).unwrap(),
        1,
        sequence,
        u32::MAX,
        vec![9],
    )
    .unwrap()
}

fn receipt(sender: u64) -> ScriptRpcReceipt {
    ScriptRpcReceipt {
        attachment_identity: None,
        sender: ConnectionId(sender),
        entity: Entity::PLACEHOLDER,
        received_frame: 14,
    }
}

#[test]
fn reject_non_owner_wrong_direction_and_replays_before_dispatch() {
    let mut inbox = inbox();
    assert_eq!(
        inbox.receive(
            ReplicationBridgeRole::Server,
            receipt(2),
            Some(ConnectionId(1)),
            call(1)
        ),
        Err(ScriptRpcError::NotOwner)
    );
    assert_eq!(
        inbox.receive(
            ReplicationBridgeRole::Client,
            receipt(1),
            Some(ConnectionId(1)),
            call(1)
        ),
        Err(ScriptRpcError::WrongDirection)
    );
    assert!(inbox.pop().is_none());
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(1),
        )
        .unwrap();
    assert_eq!(
        inbox.receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(1)
        ),
        Err(ScriptRpcError::Replay)
    );
    let invocation = inbox.pop().unwrap();
    assert_eq!(invocation.context.sender, ConnectionId(1));
    assert_eq!(invocation.context.network_entity.get(), u64::MAX);
    assert_eq!(invocation.context.input_tick, u32::MAX);
    assert_eq!(invocation.context.received_frame, 14);
    assert_eq!(invocation.payload, [9]);
    assert!(inbox.pop().is_none());
}

#[test]
fn flooding_peer_is_bounded_and_does_not_consume_another_peers_budget() {
    let mut inbox = inbox();
    for sequence in 1..=MAX_PENDING_PER_PEER as u64 {
        inbox
            .receive(
                ReplicationBridgeRole::Server,
                receipt(1),
                Some(ConnectionId(1)),
                call(sequence),
            )
            .unwrap();
    }
    let retry = MAX_PENDING_PER_PEER as u64 + 1;
    assert_eq!(
        inbox.receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(retry)
        ),
        Err(ScriptRpcError::Capacity)
    );
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(2),
            Some(ConnectionId(2)),
            call(1),
        )
        .unwrap();
    inbox.pop().unwrap();
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(retry),
        )
        .unwrap();
    let mut peer_two = false;
    while let Some(invocation) = inbox.pop() {
        peer_two |= invocation.context.sender == ConnectionId(2);
    }
    assert!(peer_two);
    assert_eq!(inbox.pending_bytes, 0);
}

#[test]
fn disconnect_and_session_restart_discard_queued_calls_and_sequence_state() {
    let mut inbox = inbox();
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(90),
        )
        .unwrap();
    inbox.synchronize(1, &[ConnectionId(2)]);
    assert!(inbox.pop().is_none());
    assert_eq!(
        inbox.receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(91)
        ),
        Err(ScriptRpcError::PeerNotReady)
    );
    inbox.synchronize(1, &[ConnectionId(1), ConnectionId(2)]);
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(1),
        )
        .unwrap();
    assert_eq!(inbox.allocate_sequence().unwrap(), 1);
    inbox.synchronize(2, &[ConnectionId(1)]);
    assert!(inbox.pop().is_none());
    assert_eq!(inbox.allocate_sequence().unwrap(), 1);
    inbox
        .receive(
            ReplicationBridgeRole::Server,
            receipt(1),
            Some(ConnectionId(1)),
            call(1),
        )
        .unwrap();
}

#[test]
fn rpc_admission_uses_the_shared_contract_instead_of_local_script_identity() {
    use crate::replication::script::discover_script_replication_catalog;
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldMapResource, seal_script_layout_fingerprint,
    };
    use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};
    let build = |local_id| {
        let entry = seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: local_id,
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
        let method = ScriptRpcMethod {
            id: 7,
            script_type: local_id,
            signature: 8,
            direction: ScriptRpcDirection::Server,
            require_owner: true,
            predict: false,
        };
        let mut types = ScriptTypeMap::new();
        types.register(
            ScriptTypeId(local_id),
            format!("Local.Actor{local_id}"),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        types
            .register_network_contract(ScriptTypeId(local_id), u64::MAX)
            .unwrap();
        types.register_rpc(method).unwrap();
        let catalog = discover_script_replication_catalog(
            &FieldMapResource::from_entries(vec![entry]),
            &types,
        )
        .unwrap();
        let mut inbox = ScriptRpcInbox::default();
        inbox.register(method).unwrap();
        (catalog, inbox)
    };
    let (rust, rust_rpc) = build(1);
    let (managed, managed_rpc) = build(2);
    assert_ne!(rust_rpc.schema_digest(), managed_rpc.schema_digest());
    assert_eq!(rust.schema(), managed.schema());
    assert_eq!(
        rust_rpc.network_schema_digest(&rust).unwrap(),
        managed_rpc.network_schema_digest(&managed).unwrap()
    );
}

#[test]
fn predicted_rpc_contract_requires_server_ownership_and_changes_the_schema() {
    let method = ScriptRpcMethod {
        id: 1,
        script_type: 2,
        signature: 3,
        direction: ScriptRpcDirection::Server,
        require_owner: true,
        predict: true,
    };
    assert!(method.is_valid());
    assert!(
        !ScriptRpcMethod {
            require_owner: false,
            ..method
        }
        .is_valid()
    );
    assert!(
        !ScriptRpcMethod {
            direction: ScriptRpcDirection::Client,
            require_owner: false,
            ..method
        }
        .is_valid()
    );
    let mut predicted = ScriptRpcInbox::default();
    predicted.register(method).unwrap();
    let mut ordinary = ScriptRpcInbox::default();
    ordinary
        .register(ScriptRpcMethod {
            predict: false,
            ..method
        })
        .unwrap();
    assert_ne!(predicted.schema_digest(), ordinary.schema_digest());
}
