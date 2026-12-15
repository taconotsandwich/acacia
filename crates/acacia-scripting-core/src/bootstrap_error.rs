//! Why the managed bootstrap failed.
//!
//! The generated managed bootstrap reports its failure through
//! [`acacia_managed_report_bootstrap_error`] before it returns a failure code,
//! and the host takes the message with [`take`] once the call returns. The slot
//! is process-wide, since the host may run the bootstrap on any thread.

use crate::report_slot::ReportSlot;

static DETAIL: ReportSlot = ReportSlot::new("managed bootstrap error");

/// Take the message the last failed managed bootstrap reported, if any.
pub fn take() -> Option<String> {
    DETAIL.take()
}

/// Record why the managed bootstrap failed, replacing any earlier message. A
/// blank message clears it.
///
/// # Safety
///
/// `message` must point to `len` readable bytes, or be null with `len` 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_managed_report_bootstrap_error(message: *const u8, len: i32) {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the managed bootstrap passes its UTF-8 message pinned, as
        // `len` bytes at `message`, for the length of the call.
        DETAIL.record(unsafe { acacia_ffi_abi::slice(message, len) });
    })
}

#[cfg(test)]
#[path = "tests/bootstrap_error/mod.rs"]
mod tests;
