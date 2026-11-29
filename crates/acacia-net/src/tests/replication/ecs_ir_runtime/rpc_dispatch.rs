use super::readiness::transfer;
use super::rpc::{pair, target};
use super::*;
use crate::ffi::{capture_script_rpc as capture, take_script_rpc_calls as take_calls};
use crate::rpc::{ScriptRpcInbox, queue_script_rpc};
use {
    acacia_script_fields::GCHandle,
    acacia_scripting_core::{
        CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId,
        dispatch::ScriptDispatcher,
    },
};

fn slot(entity: acacia_core::Entity, handle: u64) -> ScriptSlot {
    ScriptSlot::new(
        GCHandle(handle),
        u64::from(entity.generation()) << 32 | u64::from(entity.index()),
        CallbackMask::NONE,
    )
}

fn queued_calls(handle: u64) -> (App, acacia_core::Entity) {
    let _ = take_calls();
    let (mut server, mut client) = pair();
    let (entity, _) = target(&mut server, 7);
    let (client_entity, _) = target(&mut client, 7);
    server
        .world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            ScriptTypeId(2),
            ManagedScriptEntry::new(slot(entity, handle), Vec::new()),
            0,
        )
        .unwrap();
    server.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(capture),
    });
    server
        .world
        .insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
            callback_scope,
        ));
    super::rpc::at_fixed_step(&mut client, u64::from(u32::MAX));
    for payload in [&[8][..], &[9][..]] {
        queue_script_rpc(&mut client.world, client_entity, 1, None, payload).unwrap();
    }
    ecs_ir_emit(&mut client.world);
    transfer(&client, &server);
    ecs_ir_apply(&mut server.world);
    let method = server.world.resource::<ScriptRpcInbox>().method(1).unwrap();
    server
        .world
        .resource_mut::<ScriptRpcInbox>()
        .synchronize_owned_methods([method])
        .unwrap();
    (server, entity)
}

#[test]
fn generated_rpcs_wait_for_hydration_then_dispatch_in_order_with_host_context() {
    let (mut server, entity) = queued_calls(0);
    crate::rpc::dispatch::dispatch_script_rpcs(&mut server.world);
    assert_eq!(server.world.resource::<ScriptRpcInbox>().pending_len(), 2);
    assert!(take_calls().is_empty());
    server
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(entity, ScriptTypeId(2), slot(entity, 77), 0)
        .unwrap();
    crate::rpc::dispatch::dispatch_script_rpcs(&mut server.world);
    assert_eq!(server.world.resource::<ScriptRpcInbox>().pending_len(), 0);
    {
        let calls = take_calls();
        assert_eq!(calls.len(), 2);
        for (index, (entry, payload)) in calls.iter().enumerate() {
            assert_eq!(entry.gc_handle, 77);
            assert_eq!(entry.method_id, 1);
            assert_eq!(u64::from_le_bytes(payload[..8].try_into().unwrap()), 7);
            assert_eq!(
                u64::from_le_bytes(payload[16..24].try_into().unwrap()),
                index as u64 + 1
            );
            assert_eq!(
                u32::from_le_bytes(payload[32..36].try_into().unwrap()),
                u32::MAX
            );
            assert_eq!(&payload[40..], &[index as u8 + 8]);
        }
    }
}

#[test]
fn replacing_a_script_attachment_discards_calls_received_for_the_previous_instance() {
    let (mut server, entity) = queued_calls(77);
    let store = server.world.resource_mut::<ManagedScriptStore>();
    store.remove(entity, ScriptTypeId(2));
    store
        .insert(
            entity,
            ScriptTypeId(2),
            ManagedScriptEntry::new(slot(entity, 88), Vec::new()),
            0,
        )
        .unwrap();
    crate::rpc::dispatch::dispatch_script_rpcs(&mut server.world);
    assert_eq!(server.world.resource::<ScriptRpcInbox>().pending_len(), 0);
    assert!(take_calls().is_empty());
}

fn callback_scope(
    world: &mut acacia_ecs::World,
    callback: &mut dyn FnMut(&mut acacia_ecs::World),
) -> bool {
    use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
    acacia_scripting_core::ffi::world_ptr::enter_world(world, |scope| {
        scope.with_mut(|world| {
            let mut scope = DeferredWorldScope::enter(world);
            callback(scope.world());
            scope.commit();
            flush_core_commands(world);
        });
        true
    })
    .expect("no world is bound")
}

#[test]
fn managed_rpc_input_commands_wait_for_the_host_callback_scope() {
    use acacia_scripting_core::ScriptDispatchScope;
    let (mut server, _) = queued_calls(77);
    server.world.remove_resource::<ScriptDispatchScope>();
    server.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(crate::ffi::acknowledge_and_capture),
    });
    crate::rpc::dispatch::dispatch_script_rpcs(&mut server.world);
    assert_eq!(server.world.resource::<ScriptRpcInbox>().pending_len(), 2);
    assert!(take_calls().is_empty());
    server
        .world
        .insert_resource(ScriptDispatchScope::new(callback_scope));
    crate::rpc::dispatch::dispatch_script_rpcs(&mut server.world);
    assert_eq!(take_calls().len(), 2);
    // Both calls carry the same tick, so the second acknowledgment is a
    // replay and its caller is told so.
    assert_eq!(
        crate::ffi::take_acknowledgments(),
        [0, crate::ffi::net_status::Conflict]
    );
    let progress = server
        .world
        .resource::<crate::replication::ScriptInputProgress>();
    assert_eq!(progress.server.len(), 1);
    assert_eq!(
        progress.server.values().next().unwrap().sequence,
        crate::prediction::InputSeq(u32::MAX)
    );
    assert!(
        server
            .world
            .get_resource::<crate::rpc::ScriptRpcExecution>()
            .is_none()
    );
    assert!(acacia_scripting_core::ffi::access::read_world(|_| ()).is_none());
}
