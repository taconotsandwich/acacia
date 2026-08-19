//! The one id space for every `u64` handle the host hands out.
//!
//! Asset handles, group handles, node load operations and save operations all
//! live in tables of their own, but they draw their ids from this counter so a
//! number that names one of them can never name another. It is deliberately
//! free of any dependency: the asset tables need it in a build with no managed
//! host at all.

use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

pub fn alloc_handle() -> u64 {
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    if handle == 0 {
        return NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    }
    handle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_handle_returns_nonzero() {
        let h = alloc_handle();
        assert_ne!(h, 0);
    }

    #[test]
    fn alloc_handle_returns_unique_values() {
        let h1 = alloc_handle();
        let h2 = alloc_handle();
        assert_ne!(h1, h2);
    }
}
