//! Test-only dispatch adapter that keeps unsafe code inside the FFI boundary.

use std::sync::OnceLock;

static HANDLER: OnceLock<fn(&mut [u8]) -> u32> = OnceLock::new();

pub(crate) fn install(handler: fn(&mut [u8]) -> u32) {
    let installed = *HANDLER.get_or_init(|| handler);
    assert!(
        std::ptr::fn_addr_eq(installed, handler),
        "conflicting test dispatch handlers"
    );
}

pub(crate) unsafe extern "C" fn dispatch_packet_adapter(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    let handler = *HANDLER
        .get()
        .expect("test dispatch handler is not installed");
    // SAFETY: Per the `ManagedScriptDispatchPacketFn` contract, the dispatcher supplies
    // exclusive access to a writable packet of exactly `packet_len` bytes for the duration
    // of this synchronous call.
    let packet = unsafe { super::common::slice_arg_mut(packet_ptr, packet_len as usize) };
    handler(packet)
}
