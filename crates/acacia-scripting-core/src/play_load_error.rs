//! Why the editor's managed play assembly failed to load.
//!
//! The managed reload bridge reports its failure through
//! [`acacia_managed_report_play_load_error`] before it returns a failure code,
//! and the host takes the message with [`take`] once the call returns. The slot
//! is process-wide, since the host may load the assembly on any thread.

use crate::report_slot::ReportSlot;

static DETAIL: ReportSlot = ReportSlot::new("managed play load error");

/// Take the message the last failed play assembly load reported, if any.
pub fn take() -> Option<String> {
    DETAIL.take()
}

/// Record why the play assembly failed to load, replacing any earlier message.
/// A blank message clears it.
///
/// # Safety
///
/// `message` must point to `len` readable bytes, or be null with `len` 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_managed_report_play_load_error(message: *const u8, len: i32) {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the managed reload bridge passes its UTF-8 message pinned, as
        // `len` bytes at `message`, for the length of the call.
        DETAIL.record(unsafe { acacia_ffi_abi::slice(message, len) });
    })
}

#[cfg(test)]
#[path = "tests/play_load_error/mod.rs"]
mod tests;
