use super::rpc::{pair, target};
use super::*;
use crate::ffi::{net_status, send_script_rpc_test};
use crate::rpc::{script_commands::ScriptRpcRequest, ScriptRpcError, ScriptRpcInbox};
use acacia_scripting_core::{
    script_commands::{flush_core_commands, DeferredWorldScope},
    CallbackMask, GCHandle, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId,
    StatusCode,
};

fn fixture() -> (App, acacia_core::Entity, u64) {
    let (_, mut client) = pair();
    let (entity, _) = target(&mut client, 7);
    let bits = u64::from(entity.generation()) << 32 | u64::from(entity.index());
    let store = client.world.resource_mut::<ManagedScriptStore>();
    store
        .insert(
            entity,
            ScriptTypeId(2),
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(77), bits, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    let attachment = store
        .get(entity, ScriptTypeId(2))
        .unwrap()
        .attachment_identity();
    (client, entity, attachment)
}

fn send(entity: acacia_core::Entity, attachment: u64) -> u32 {
    send_script_rpc_test(entity.into(), attachment)
}

#[test]
fn managed_sender_reports_readiness_and_shared_queue_pressure_before_flush() {
    let (mut client, entity, attachment) = fixture();
    let _world = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut client.world).unwrap();
    for commit in [false, true] {
        let scope = DeferredWorldScope::enter(&mut client.world);
        for _ in 0..1024 {
            assert_eq!(send(entity, attachment), StatusCode::Ok as u32);
        }
        assert_eq!(send(entity, attachment), net_status::Backpressure);
        if commit {
            scope.commit();
        } else {
            drop(scope);
        }
        flush_core_commands(&mut client.world);
    }
    {
        let scope = DeferredWorldScope::enter(&mut client.world);
        assert_eq!(send(entity, attachment), net_status::Backpressure);
        drop(scope);
    }
    client
        .world
        .insert_resource(EcsIrReplicationStatus::default());
    let scope = DeferredWorldScope::enter(&mut client.world);
    assert_eq!(send(entity, attachment), net_status::NotConnected);
    drop(scope);
}

#[test]
fn deferred_managed_rpc_rechecks_method_ownership_after_registration_changes() {
    let (mut client, entity, attachment) = fixture();
    let generation = client
        .world
        .resource::<ReplicationBridgeSession>()
        .status()
        .generation;
    let request = ScriptRpcRequest {
        permit: None,
        entity,
        method: 1,
        input_tick: 0,
        target: None,
        payload: vec![],
        generation,
        managed_attachment: Some((ScriptTypeId(2), attachment)),
        #[cfg(feature = "native-script-replication")]
        native_attachment: None,
    };
    let mut method = client.world.resource::<ScriptRpcInbox>().method(1).unwrap();
    method.script_type = 3;
    let mut inbox = ScriptRpcInbox::default();
    inbox.register(method).unwrap();
    client.world.insert_resource(inbox);
    assert_eq!(
        request.apply(&mut client.world),
        Err(ScriptRpcError::UnknownEntity)
    );
}
