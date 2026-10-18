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
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

fn record_allocation(bytes: usize) {
    let _ = TRACKING.try_with(|tracking| {
        if tracking.get() {
            let _ = ALLOCATIONS.try_with(|allocations| {
                allocations.set(allocations.get() + 1);
            });
            let _ = BYTES.try_with(|total| {
                total.set(total.get() + bytes);
            });
        }
    });
}

unsafe impl GlobalAlloc for ThreadCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// How many allocations `run` made on this thread.
pub fn allocations_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (result, counted) = counted_during(run);
    (result, counted.allocations)
}

/// How many bytes `run` allocated on this thread, a reallocation counting
/// its new size.
pub fn bytes_allocated_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (result, counted) = counted_during(run);
    (result, counted.bytes)
}

struct Counted {
    allocations: usize,
    bytes: usize,
}

fn counted_during<T>(run: impl FnOnce() -> T) -> (T, Counted) {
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
    BYTES.with(|total| total.set(0));
    let guard = TrackingGuard;
    let result = run();
    let counted = Counted {
        allocations: ALLOCATIONS.with(Cell::get),
        bytes: BYTES.with(Cell::get),
    };
    drop(guard);
    (result, counted)
}
