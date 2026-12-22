use super::*;
use crate::net_status;
use crate::ready_pair::{PEER, ReadyPair, SCRIPT_TYPE, SERVER_RPC, owned_entity};
use acacia_app::App;
use acacia_core::Entity;
use acacia_net::replication::EcsIrReplicationStatus;
use acacia_net::rpc::take_script_rpc;
use acacia_script_fields::GCHandle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::ffi_entity;
use acacia_scripting_core::ffi::world_ptr::{cross_world, enter_world};
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
use acacia_scripting_core::{CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot};

/// Attaches a managed script to `entity` and returns the request of a call it
/// makes to the server.
fn attached_call(app: &mut App, entity: Entity) -> FfiScriptRpcRequest {
    let script_type = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE);
    let slot = ScriptSlot::new(GCHandle(77), ffi_entity(entity).0, CallbackMask::NONE);
    let store = app.world.resource_mut::<ManagedScriptStore>();
    store
        .insert(entity, script_type, ManagedScriptEntry::new(slot, Vec::new()), 0)
        .unwrap();
    FfiScriptRpcRequest {
        entity: ffi_entity(entity).0,
        script_type: SCRIPT_TYPE,
        attachment: store.get(entity, script_type).unwrap().attachment_identity(),
        method: SERVER_RPC,
        target: 255,
        ..Default::default()
    }
}

fn send(request: &FfiScriptRpcRequest, payload: &[u8]) -> u32 {
    // SAFETY: `payload` is readable for its length during the call.
    unsafe { acacia_net_script_rpc_send(request, payload.as_ptr(), payload.len() as i32) }
}

#[test]
fn rpc_request_layout_and_null_validation() {
    assert_eq!(std::mem::size_of::<FfiScriptRpcRequest>(), 48);
    assert_eq!(std::mem::offset_of!(FfiScriptRpcRequest, recipient), 32);
    assert_eq!(std::mem::offset_of!(FfiScriptRpcRequest, target), 40);
    assert_eq!(
        // SAFETY: the export refuses the null request before it reads anything, and the null
        // payload with length 0 is an empty buffer.
        unsafe { acacia_net_script_rpc_send(std::ptr::null(), std::ptr::null(), 0) },
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(peek_last_error(), "request: null pointer");
}

#[test]
fn a_managed_call_reaches_the_server_at_once_or_on_commit() {
    let mut pair = ReadyPair::new();
    let target = owned_entity(&mut pair.server);
    let caller = owned_entity(&mut pair.client);
    let request = attached_call(&mut pair.client, caller);
    enter_world(&mut pair.client.world, |scope| {
        assert_eq!(send(&request, &[1]), StatusCode::Ok as u32);
        scope.with_mut(|world| {
            let mut discarded = DeferredWorldScope::enter(world);
            let status = cross_world(discarded.world(), || send(&request, &[2]));
            assert_eq!(status, StatusCode::Ok as u32);
            drop(discarded);
            flush_core_commands(world);

            let mut deferred = DeferredWorldScope::enter(world);
            let status = cross_world(deferred.world(), || send(&request, &[3]));
            assert_eq!(status, StatusCode::Ok as u32);
            deferred.commit();
            flush_core_commands(world);
        });
    })
    .expect("no world is bound");
    pair.client_to_server();
    pair.server.update();
    let calls = std::iter::from_fn(|| take_script_rpc(&mut pair.server.world))
        .map(|call| (call.context.entity(), call.context.sender(), call.payload))
        .collect::<Vec<_>>();
    assert_eq!(calls, [(target, PEER, vec![1]), (target, PEER, vec![3])]);
}

#[test]
fn a_managed_call_reports_queue_pressure_and_an_unready_peer() {
    let mut pair = ReadyPair::new();
    let caller = owned_entity(&mut pair.client);
    let request = attached_call(&mut pair.client, caller);
    enter_world(&mut pair.client.world, |scope| {
        scope.with_mut(|world| {
            let mut deferred = DeferredWorldScope::enter(world);
            for _ in 0..1024 {
                let status = cross_world(deferred.world(), || send(&request, &[]));
                assert_eq!(status, StatusCode::Ok as u32);
            }
            let status = cross_world(deferred.world(), || send(&request, &[]));
            assert_eq!(status, net_status::Backpressure);
            drop(deferred);
            world.insert_resource(EcsIrReplicationStatus::default());
        });
        assert_eq!(send(&request, &[]), net_status::NotConnected);
    })
    .expect("no world is bound");
}

#[test]
fn a_call_without_a_live_sender_is_refused() {
    let mut pair = ReadyPair::new();
    let caller = owned_entity(&mut pair.client);
    let request = attached_call(&mut pair.client, caller);
    assert_eq!(send(&request, &[]), net_status::WorldUnavailable);
    assert_eq!(peek_last_error(), "world is unavailable");
    enter_world(&mut pair.client.world, |_| {
        let unknown_method = FfiScriptRpcRequest {
            method: SERVER_RPC + 1,
            ..request
        };
        assert_eq!(send(&unknown_method, &[]), StatusCode::InvalidArgument as u32);
        let detached = FfiScriptRpcRequest {
            attachment: request.attachment + 1,
            ..request
        };
        assert_eq!(send(&detached, &[]), StatusCode::EntityDead as u32);
    })
    .expect("no world is bound");
}

#[test]
fn every_rpc_error_has_its_status_and_message() {
    for (error, status) in [
        (ScriptRpcError::InvalidMethod, StatusCode::InvalidArgument as u32),
        (ScriptRpcError::CommandsUnavailable, net_status::WorldUnavailable),
        (ScriptRpcError::UnknownMethod, StatusCode::InvalidArgument as u32),
        (ScriptRpcError::WrongDirection, net_status::Conflict),
        (ScriptRpcError::NotOwner, net_status::Conflict),
        (ScriptRpcError::UnknownEntity, StatusCode::EntityDead as u32),
        (ScriptRpcError::EntityNotVisible, net_status::Conflict),
        (ScriptRpcError::PeerNotReady, net_status::NotConnected),
        (ScriptRpcError::Replay, net_status::Conflict),
        (ScriptRpcError::Capacity, net_status::Backpressure),
        (ScriptRpcError::SequenceExhausted, net_status::Conflict),
        (ScriptRpcError::EntityNotNetworked, StatusCode::InvalidArgument as u32),
    ] {
        let message = error.to_string();
        assert_eq!(rpc_error(error), status, "{message}");
        assert_eq!(peek_last_error(), message);
    }
}
