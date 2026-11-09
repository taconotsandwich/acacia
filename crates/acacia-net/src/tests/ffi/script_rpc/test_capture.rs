use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchMethodEntry, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
};
use std::cell::RefCell;

thread_local! {
    static CALLS: RefCell<Vec<(DispatchMethodEntry, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
}

/// Records the method entries of a dispatch packet and answers it.
///
/// # Safety
///
/// The dispatch host's contract: `packet` points to `length` initialized,
/// writable bytes that nothing else touches until this returns.
pub(crate) unsafe extern "C" fn capture(packet: *mut u8, length: u32) -> u32 {
    // SAFETY: The dispatch host passes its live packet of `length` bytes.
    let bytes = unsafe { acacia_scripting_core::abi::slice_mut(packet, length) }.unwrap();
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
    let request = super::FfiScriptRpcRequest {
        entity: entity.0,
        script_type: 2,
        attachment,
        method: 1,
        target: 255,
        ..Default::default()
    };
    // SAFETY: The request and empty payload are valid; the entrypoint validates the world scope.
    unsafe { super::acacia_net_script_rpc_send(&request, std::ptr::null(), 0) }
}

#[test]
fn rpc_request_layout_and_null_validation() {
    use super::FfiScriptRpcRequest;
    assert_eq!(std::mem::size_of::<FfiScriptRpcRequest>(), 48);
    assert_eq!(std::mem::offset_of!(FfiScriptRpcRequest, recipient), 32);
    assert_eq!(std::mem::offset_of!(FfiScriptRpcRequest, target), 40);
    assert_eq!(
        // SAFETY: the export refuses the null request before it reads anything, and the null
        // payload with length 0 is an empty buffer.
        unsafe { super::acacia_net_script_rpc_send(std::ptr::null(), std::ptr::null(), 0) },
        acacia_scripting_core::StatusCode::InvalidArgument as u32
    );
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "request: null pointer"
    );
}
