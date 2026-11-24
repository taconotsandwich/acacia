use crate::script_fatal::{self, EngineAccessFatal, EngineAccessViolation};
use crate::script_packet::{
    PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PHASE_ENTRY_FLAG_INVOKE, PacketHeader, PacketView,
};

use super::*;

unsafe extern "C" fn echo_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: Tests hand `echo_dispatch` only to `ManagedPhasePacket::dispatch`, which passes its
    // own request `Vec`, resized to the full packet capacity (at most `MAX_PACKET_BYTES`) and
    // holding the encoded phase request, as `packet_ptr` with exactly that length, borrowed
    // exclusively for this call.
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

fn report_engine_fatal(message: &str) {
    script_fatal::report(EngineAccessFatal {
        violation: EngineAccessViolation::DetachedScript,
        entity_bits: 0x1234,
        script_type_id: 0x5678,
        message: message.to_owned(),
    });
}

unsafe extern "C" fn fatal_error_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `fatal_error_dispatch` is reached only through `ManagedPhasePacket::dispatch`, so
    // `packet_ptr` and `packet_len` are that packet's initialized `Vec` and its full writable
    // length; the fatal report goes to a separate thread-local scope and never aliases the buffer.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).unwrap().header();
    let detail = b"managed callback failed";
    report_engine_fatal("fatal context from managed callback");
    packet.fill(0);
    packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail.len()].copy_from_slice(detail);
    let used_bytes = (PACKET_HEADER_BYTES + detail.len()) as u32;
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
        status: PacketStatus::FatalManaged,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset: PACKET_HEADER_BYTES as u32,
        payload_length: detail.len() as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::FatalManaged)
}

unsafe extern "C" fn fatal_malformed_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `fatal_malformed_dispatch` runs only as a `ManagedPhasePacket::dispatch` callback,
    // which lends its whole request `Vec` (pointer plus full length, all initialized) exclusively
    // for the call; zeroing it stays inside those `packet_len` bytes.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    report_engine_fatal("fatal context from malformed callback response");
    packet.fill(0);
    u32::from(PacketStatus::FatalManaged)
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
                fixed_blob: Default::default(),
            }],
        )
        .unwrap();
    assert_eq!(packet.crossing_count(), 1);
    assert!(packet.crossing_bytes() >= MIN_PACKET_CAPACITY as u64);
}

#[test]
fn declared_packet_rejects_response_identity_mismatch() {
    unsafe extern "C" fn wrong_identity(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        // SAFETY: `wrong_identity` is only given to the `ManagedPhasePacket::dispatch` call below,
        // so `packet_ptr`/`packet_len` describe that packet's whole initialized request `Vec`,
        // which nothing else reads or writes until this callback returns.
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

#[test]
fn failed_dispatch_drains_fatal_before_next_dispatch_on_same_thread() {
    script_fatal::clear();
    let mut packet = ManagedPhasePacket::default();
    let error = packet
        .dispatch(
            fatal_error_dispatch,
            21,
            ScriptDispatchPhase::Update,
            0.0,
            &[],
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("managed callback failed"));
    assert!(message.contains("fatal context from managed callback"));
    assert!(!script_fatal::is_pending());

    packet
        .dispatch(echo_dispatch, 21, ScriptDispatchPhase::Update, 0.0, &[])
        .unwrap();
    assert!(!script_fatal::is_pending());
}

#[test]
fn malformed_response_drains_fatal_before_next_dispatch_on_same_thread() {
    script_fatal::clear();
    let mut packet = ManagedPhasePacket::default();
    let error = packet
        .dispatch(
            fatal_malformed_dispatch,
            22,
            ScriptDispatchPhase::LateUpdate,
            0.0,
            &[],
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("malformed packet"));
    assert!(message.contains("fatal context from malformed callback response"));
    assert!(!script_fatal::is_pending());

    packet
        .dispatch(echo_dispatch, 22, ScriptDispatchPhase::LateUpdate, 0.0, &[])
        .unwrap();
    assert!(!script_fatal::is_pending());
}
