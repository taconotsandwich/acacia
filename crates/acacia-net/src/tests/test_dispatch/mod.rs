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

pub(crate) unsafe extern "C" fn dispatch_packet_adapter(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    let handler = *HANDLER
        .get()
        .expect("test dispatch handler is not installed");
    let packet = if packet_len == 0 {
        &mut []
    } else {
        // SAFETY: For nonzero `packet_len`, the dispatcher passes a non-null, aligned pointer
        // to its initialized packet buffer and grants exclusive access to exactly `packet_len`
        // bytes for this synchronous call.
        unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) }
    };
    handler(packet)
}
