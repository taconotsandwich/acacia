//! Thread-local allocation counting for test binaries.
//!
//! A consumer that wants allocation counting declares
//! `#[global_allocator] static X: ThreadCountingAllocator = ThreadCountingAllocator;`
//! in its own `#[cfg(test)]` code. Without that declaration, this module is inert.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

pub struct ThreadCountingAllocator;

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn record_allocation() {
    let _ = TRACKING.try_with(|tracking| {
        if tracking.get() {
            let _ = ALLOCATIONS.try_with(|allocations| {
                allocations.set(allocations.get() + 1);
            });
        }
    });
}

unsafe impl GlobalAlloc for ThreadCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

pub fn allocations_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    struct TrackingGuard;

    impl Drop for TrackingGuard {
        fn drop(&mut self) {
            TRACKING.with(|tracking| tracking.set(false));
        }
    }

    TRACKING.with(|tracking| {
        assert!(!tracking.replace(true), "allocation tracking cannot nest");
    });
    ALLOCATIONS.with(|allocations| allocations.set(0));
    let guard = TrackingGuard;
    let result = run();
    let count = ALLOCATIONS.with(Cell::get);
    drop(guard);
    (result, count)
}
