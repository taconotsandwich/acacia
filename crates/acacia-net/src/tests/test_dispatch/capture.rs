//! Dispatch packets that record the script RPCs they carry.

use std::cell::RefCell;

use acacia_scripting_core::script_packet::{
    DispatchControlRecord, DispatchMethodEntry, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus,
    PacketView, ScriptDispatchControl,
};

use crate::rpc::ScriptRpcError;

thread_local! {
    static CALLS: RefCell<Vec<(DispatchMethodEntry, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    static ACKNOWLEDGMENTS: RefCell<Vec<Option<Result<(), ScriptRpcError>>>> = const { RefCell::new(Vec::new()) };
}

/// Records the method entries of a dispatch packet and answers it.
///
/// # Safety
///
/// The dispatch host's contract: `packet` points to `length` initialized,
/// writable bytes that nothing else touches until this returns.
pub(crate) unsafe extern "C" fn capture(packet: *mut u8, length: u32) -> u32 {
    // SAFETY: The dispatch host passes its live packet of `length` bytes.
    let bytes = unsafe { acacia_ffi_abi::slice_mut(packet, length) }.unwrap();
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

/// What [`acknowledge_and_capture`] got back, oldest first. An entry is `None`
/// when no world was bound.
pub(crate) fn take_acknowledgments() -> Vec<Option<Result<(), ScriptRpcError>>> {
    ACKNOWLEDGMENTS.take()
}

/// Acknowledges the current input, then records the packet like [`capture`].
///
/// # Safety
///
/// The contract of [`capture`].
pub(crate) unsafe extern "C" fn acknowledge_and_capture(packet: *mut u8, length: u32) -> u32 {
    assert!(acacia_scripting_core::script_commands::is_deferred());
    let acknowledgment = acacia_scripting_core::ffi::access::read_world(crate::engine::acknowledge_rpc_input);
    ACKNOWLEDGMENTS.with_borrow_mut(|acknowledgments| acknowledgments.push(acknowledgment));
    // SAFETY: Forward the exact packet supplied by the managed dispatch host.
    unsafe { capture(packet, length) }
}
