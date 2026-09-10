use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchMethodEntry, PacketHeader, PacketStatus, PacketView,
    ScriptDispatchControl, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
};
use std::cell::RefCell;

thread_local! {
    static CALLS: RefCell<Vec<(DispatchMethodEntry, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) unsafe extern "C" fn capture(packet: *mut u8, length: u32) -> u32 {
    // SAFETY: This test callback receives the host's live writable packet.
    let bytes = unsafe { std::slice::from_raw_parts_mut(packet, length as usize) };
    let view = PacketView::decode_request(bytes).unwrap();
    let request = view.header();
    for control in view
        .records::<DispatchControlRecord>(request.records_offset, request.record_count, "control")
        .unwrap()
    {
        assert_eq!(control.control, ScriptDispatchControl::InvokeMethod);
        for entry in view
            .records::<DispatchMethodEntry>(control.entries_offset, control.entry_count, "methods")
            .unwrap()
        {
            let payload = view
                .byte_range(entry.arguments_offset, entry.arguments_length, "arguments")
                .unwrap()
                .to_vec();
            CALLS.with(|calls| calls.borrow_mut().push((entry, payload)));
        }
    }
    bytes.fill(0);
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
    .encode(bytes)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

pub(crate) fn take_calls() -> Vec<(DispatchMethodEntry, Vec<u8>)> {
    CALLS.with(|calls| std::mem::take(&mut *calls.borrow_mut()))
}

pub(crate) fn send(entity: acacia_scripting_core::FfiEntity, attachment: u64) -> u32 {
    // SAFETY: The empty payload is valid; the entrypoint validates the world scope.
    unsafe {
        super::acacia_net_script_rpc_send(entity, 2, attachment, 1, 0, 255, 0, std::ptr::null(), 0)
    }
}
