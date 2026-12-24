//! The id space that asset handles share with other `u64` handles.
//!
//! Asset handles, asset group handles, zone schema handles, MIDI devices and
//! async paths all live in tables of their own, but they draw their ids from
//! this counter so a number that names one of them can never name another. The
//! ids of an `acacia_ffi_abi::HandleTable` are unique in that table only. The
//! counter is deliberately free of any dependency: the asset tables need it in
//! a build with no managed host at all.

use core::sync::atomic::{AtomicU64, Ordering};

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

pub fn alloc_handle() -> u64 {
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    if handle == 0 {
        return NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    }
    handle
}

#[cfg(test)]
#[path = "tests/handle_ids/mod.rs"]
mod tests;
