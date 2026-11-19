use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAllocator;

thread_local! {
    static COUNT_CURRENT_THREAD: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static DEALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static ALLOCATION_BYTES: Cell<u64> = const { Cell::new(0) };
    static DEALLOCATION_BYTES: Cell<u64> = const { Cell::new(0) };
    static PEAK_LIVE_BYTES: Cell<u64> = const { Cell::new(0) };
}

fn record_allocation(bytes: usize) {
    let enabled = COUNT_CURRENT_THREAD.try_with(Cell::get).unwrap_or(false);
    if enabled {
        let _ = ALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ =
            ALLOCATION_BYTES.try_with(|count| count.set(count.get().saturating_add(bytes as u64)));
        let allocated = ALLOCATION_BYTES.with(Cell::get);
        let released = DEALLOCATION_BYTES.with(Cell::get);
        PEAK_LIVE_BYTES.with(|peak| peak.set(peak.get().max(allocated.saturating_sub(released))));
    }
}

fn record_deallocation(bytes: usize) {
    let enabled = COUNT_CURRENT_THREAD.try_with(Cell::get).unwrap_or(false);
    if enabled {
        let _ = DEALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ = DEALLOCATION_BYTES
            .try_with(|count| count.set(count.get().saturating_add(bytes as u64)));
    }
}

// SAFETY: every method hands its arguments to `System` unchanged and returns
// what `System` returns, so `System`'s allocations meet the `GlobalAlloc`
// contract and every pointer freed or resized came from `System`. Counting only
// touches const-initialized thread-local `Cell`s through `try_with`, which
// neither allocates nor re-enters the allocator, and saturates instead of
// overflowing, so no method can panic.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: This forwards the exact layout from the `GlobalAlloc` caller.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: This forwards the exact layout from the `GlobalAlloc` caller.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_deallocation(layout.size());
        // SAFETY: This forwards the pointer and layout from the caller unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        record_deallocation(layout.size());
        // SAFETY: This forwards the caller's allocation tuple unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static TEST_ALLOCATOR: CountingAllocator = CountingAllocator;

struct MeasurementGuard;

impl Drop for MeasurementGuard {
    fn drop(&mut self) {
        COUNT_CURRENT_THREAD.with(|enabled| enabled.set(false));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MemoryOperations {
    pub(crate) allocations: u64,
    pub(crate) deallocations: u64,
    pub(crate) allocated_bytes: u64,
    pub(crate) deallocated_bytes: u64,
    pub(crate) peak_live_bytes: u64,
}

pub(crate) fn measure_memory_operations(run: impl FnOnce()) -> MemoryOperations {
    COUNT_CURRENT_THREAD.with(|enabled| {
        assert!(
            !enabled.replace(true),
            "allocation measurements cannot be nested"
        );
    });
    ALLOCATION_COUNT.with(|count| count.set(0));
    DEALLOCATION_COUNT.with(|count| count.set(0));
    ALLOCATION_BYTES.with(|count| count.set(0));
    DEALLOCATION_BYTES.with(|count| count.set(0));
    PEAK_LIVE_BYTES.with(|count| count.set(0));
    let guard = MeasurementGuard;
    run();
    drop(guard);
    MemoryOperations {
        allocations: ALLOCATION_COUNT.with(Cell::get),
        deallocations: DEALLOCATION_COUNT.with(Cell::get),
        allocated_bytes: ALLOCATION_BYTES.with(Cell::get),
        deallocated_bytes: DEALLOCATION_BYTES.with(Cell::get),
        peak_live_bytes: PEAK_LIVE_BYTES.with(Cell::get),
    }
}
