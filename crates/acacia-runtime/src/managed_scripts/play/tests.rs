use std::cell::Cell;
use std::sync::Mutex;

use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

mod cleanup;
mod detach;
mod reload;
mod session;
mod shutdown;

static GENERATION_TEST_SERIAL: Mutex<()> = Mutex::new(());

fn immediate_dispatch_scope(
    world: &mut acacia_ecs::World,
    callback: &mut dyn FnMut(&mut acacia_ecs::World),
) -> bool {
    callback(world);
    true
}

thread_local! {
    static SCOPE_REPLACEMENT: Cell<Option<(acacia_core::Entity, ScriptTypeId, u64)>> =
        const { Cell::new(None) };
}

fn replace_before_dispatch_scope(
    world: &mut acacia_ecs::World,
    callback: &mut dyn FnMut(&mut acacia_ecs::World),
) -> bool {
    if let Some((entity, script_type_id, gc_handle)) = SCOPE_REPLACEMENT.with(Cell::take) {
        let store = world.resource_mut::<ManagedScriptStore>();
        store
            .remove(entity, script_type_id)
            .expect("replace existing managed script");
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(
                        GCHandle(gc_handle),
                        entity_bits(entity),
                        CallbackMask::NONE,
                    ),
                    Vec::new(),
                ),
                0,
            )
            .expect("insert replacement managed script");
    }
    callback(world);
    true
}

unsafe extern "C" fn accept_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    use acacia_scripting_core::script_packet::{
        PacketHeader, PacketStatus, PacketView, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    };

    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid managed dispatch request")
        .header();
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .expect("encode managed dispatch response");
    u32::from(PacketStatus::Ok)
}

fn install_test_dispatch(world: &mut acacia_ecs::World) {
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        immediate_dispatch_scope,
    ));
    let mut dispatcher = acacia_scripting_core::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(accept_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
}

fn rollback_test_reload(
    world: &mut acacia_ecs::World,
    retry_snapshot: &super::ManagedScriptRetrySnapshot,
) -> Result<(), String> {
    acacia_scripting::ffi::script::discard_all_managed_script_storage(world);
    acacia_scripting::ffi::script::reset_script_packet_storage(world)?;
    retry_snapshot.restore(world);
    Ok(())
}

fn entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}
