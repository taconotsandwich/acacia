use crate::script_packet::{
    PacketHeader, PacketView, PACKET_FLAG_RESPONSE, PHASE_ENTRY_FLAG_INVOKE,
};

use super::*;

unsafe extern "C" fn echo_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).unwrap().header();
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
    .unwrap();
    u32::from(PacketStatus::Ok)
}

#[test]
fn declared_packet_round_trips_without_world_state() {
    let mut packet = ManagedPhasePacket::default();
    packet
        .dispatch(
            echo_dispatch,
            17,
            ScriptDispatchPhase::Update,
            0.25,
            &[DispatchPhaseEntry {
                gc_handle: 1,
                entity_bits: 2,
                script_type_id: 3,
                flags: PHASE_ENTRY_FLAG_INVOKE,
            }],
        )
        .unwrap();
    assert_eq!(packet.crossing_count(), 1);
    assert!(packet.crossing_bytes() >= MIN_PACKET_CAPACITY as u64);
}

#[test]
fn declared_packet_rejects_response_identity_mismatch() {
    unsafe extern "C" fn wrong_identity(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = PacketView::decode_request(packet).unwrap().header();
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
            request_id: request.request_id + 1,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    let error = ManagedPhasePacket::default()
        .dispatch(wrong_identity, 9, ScriptDispatchPhase::LateUpdate, 0.0, &[])
        .unwrap_err();
    assert!(error.to_string().contains("identity"));
}
