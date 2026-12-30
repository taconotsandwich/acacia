use std::alloc::{GlobalAlloc, Layout, System};

/// Counting global allocator installed in project-test worker programs only.
///
/// Forwards every request to `std::alloc::System` and records process-wide
/// allocation counts and byte totals into `acacia_test::engine` atomics so
/// `TestSession` can measure per-frame heap traffic during measurement windows.
pub struct CountingAllocator;

impl CountingAllocator {
    /// Returns whether this process has serviced at least one allocation
    /// through `CountingAllocator`.
    pub fn is_installed() -> bool {
        acacia_test::engine::is_counting_allocator_installed()
    }
}

// SAFETY: Every method forwards its arguments unchanged to `System` and
// returns what `System` returns, preserving the `GlobalAlloc` contract for
// layout, alignment, and pointer provenance. Accounting touches only lock-free
// atomics in `acacia_test::engine`, which never allocate, re-enter the
// allocator, or panic.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        acacia_test::engine::mark_counting_allocator_installed();
        // SAFETY: Forwarded with the caller's exact `GlobalAlloc` layout.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            acacia_test::engine::record_allocation(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        acacia_test::engine::mark_counting_allocator_installed();
        // SAFETY: Forwarded with the caller's exact `GlobalAlloc` layout.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            acacia_test::engine::record_allocation(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Forwarded with the pointer and layout from the caller.
        unsafe { System.dealloc(ptr, layout) };
        acacia_test::engine::record_deallocation(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        acacia_test::engine::mark_counting_allocator_installed();
        // SAFETY: Forwarded with the caller's exact pointer, layout, and size.
        let resized = unsafe { System.realloc(ptr, layout, new_size) };
        if !resized.is_null() {
            acacia_test::engine::record_allocation(new_size);
            acacia_test::engine::record_deallocation(layout.size());
        }
        resized
    }
}

#[cfg(test)]
#[path = "tests/allocator.rs"]
mod tests;
