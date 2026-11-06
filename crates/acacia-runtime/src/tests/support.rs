pub(super) unsafe extern "C" fn noop_managed_play_transition() -> i32 {
    0
}

unsafe extern "C" fn accept_test_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = acacia_scripting_core::script_packet::PacketView::decode_request(packet)
            .expect("valid test dispatch packet");
        view.header()
    };
    write_managed_test_dispatch_response(
        packet,
        request,
        acacia_scripting_core::script_packet::PacketStatus::Ok,
        false,
        "",
    )
}

pub(super) fn install_test_script_dispatch_scope(world: &mut acacia_ecs::World) {
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
}

pub(super) fn install_test_managed_lifecycle_dispatcher(world: &mut acacia_ecs::World) {
    let mut dispatcher = acacia_scripting_core::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(accept_test_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
}

pub(super) fn write_managed_test_dispatch_response(
    packet: &mut [u8],
    request: acacia_scripting_core::script_packet::PacketHeader,
    status: acacia_scripting_core::script_packet::PacketStatus,
    fatal: bool,
    detail: &str,
) -> u32 {
    use acacia_scripting_core::script_packet::{
        PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    };

    packet.fill(0);
    let detail_bytes = detail.as_bytes();
    if !detail_bytes.is_empty() {
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail_bytes.len()]
            .copy_from_slice(detail_bytes);
    }
    let used_bytes = u32::try_from(PACKET_HEADER_BYTES + detail_bytes.len()).unwrap();
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | if fatal { PACKET_FLAG_FATAL } else { 0 },
        status,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset: if detail_bytes.is_empty() {
            0
        } else {
            PACKET_HEADER_BYTES as u32
        },
        payload_length: detail_bytes.len() as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(status)
}
