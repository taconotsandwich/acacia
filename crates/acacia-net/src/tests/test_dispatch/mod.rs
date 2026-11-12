//! Test-only dispatch adapter placed at the crate root because it constructs an
//! `unsafe extern "C"` function, which the `#[forbid(unsafe_code)]` replication
//! module cannot contain, while the feature-gated `ffi` module is unavailable to
//! default-feature tests.

use std::sync::OnceLock;

static HANDLER: OnceLock<fn(&mut [u8]) -> u32> = OnceLock::new();

pub(crate) fn install(handler: fn(&mut [u8]) -> u32) {
    let installed = *HANDLER.get_or_init(|| handler);
    assert!(
        std::ptr::fn_addr_eq(installed, handler),
        "conflicting test dispatch handlers"
    );
}

/// Hands a dispatched packet to the installed handler.
///
/// # Safety
///
/// When `packet_len` is above zero, `packet_ptr` points to `packet_len`
/// initialized bytes the dispatcher grants exclusively for the call.
pub(crate) unsafe extern "C" fn dispatch_packet_adapter(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    let handler = *HANDLER
        .get()
        .expect("test dispatch handler is not installed");
    // SAFETY: the dispatcher passes its initialized packet buffer, exclusive for
    // exactly `packet_len` bytes during this synchronous call.
    let packet = unsafe { acacia_scripting_core::abi::slice_mut(packet_ptr, packet_len) }
        .expect("dispatcher passes a valid packet buffer");
    handler(packet)
}
