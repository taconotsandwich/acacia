use acacia_behavior::{BehaviorInstance, BehaviorOwner, BehaviorRuntimeSet};
use acacia_ecs::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::managed_dispatch::ManagedDispatchState;
use acacia_scripting_core::script_packet::{
    PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView, ScriptStorageEpoch,
};
use acacia_scripting_core::{FfiScriptTypeId, ManagedScriptStore, StatusCode};

use super::{attach_script, condition_vm};

#[test]
fn detach_removes_only_runtimes_owned_by_the_live_attachment() {
    crate::register();
    let mut world = World::new();
    let (entity, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
    install_dispatch(&mut world);
    let owner = BehaviorOwner::new(entity, script_type_id.value(), attachment_identity);
    let survivor_owner = BehaviorOwner::new(entity, script_type_id.value(), attachment_identity + 1);
    let vm = condition_vm();
    let mut runtimes = BehaviorRuntimeSet::default();
    let removed = runtimes.insert(BehaviorInstance::new(owner, vm.clone()));
    let survivor = runtimes.insert(BehaviorInstance::new(survivor_owner, vm));
    world.add_component(entity, runtimes);

    assert_eq!(
        acacia_scripting_ffi::ffi::script::acacia_script_detach_from_world(
            &mut world,
            ffi_entity,
            FfiScriptTypeId(script_type_id.value()),
        ),
        StatusCode::Ok
    );

    let runtimes = world
        .get_component::<BehaviorRuntimeSet>(entity)
        .expect("unrelated behavior owner survives detach");
    assert!(runtimes.get(removed).is_none());
    assert!(runtimes.get(survivor).is_some());
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, script_type_id));
}

/// Gives `world` a managed host that accepts every dispatch.
pub(super) fn install_dispatch(world: &mut World) {
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(accept_dispatch);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ScriptStorageEpoch::default());
}

unsafe extern "C" fn accept_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the managed dispatcher provides its uniquely borrowed packet buffer
    // with exactly this capacity for the whole callback.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("test dispatcher receives a valid request")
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
    .expect("test dispatcher writes a response");
    u32::from(PacketStatus::Ok)
}
