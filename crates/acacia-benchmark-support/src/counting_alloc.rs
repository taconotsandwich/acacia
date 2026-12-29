use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;

mod process;
pub use process::{Heap, ProcessCountingAllocator};

pub struct ThreadCountingAllocator;

thread_local! {
    static COUNT_CURRENT_THREAD: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static DEALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static ALLOCATION_BYTES: Cell<u64> = const { Cell::new(0) };
    static DEALLOCATION_BYTES: Cell<u64> = const { Cell::new(0) };
    static PEAK_LIVE_BYTES: Cell<u64> = const { Cell::new(0) };
    static REFUSE_OVER_BYTES: Cell<usize> = const { Cell::new(usize::MAX) };
}

/// Whether this thread refuses an allocation of `bytes`, as an allocator out
/// of memory refuses it.
fn refused(bytes: usize) -> bool {
    REFUSE_OVER_BYTES.try_with(Cell::get).is_ok_and(|limit| bytes > limit)
}

fn record_allocation(bytes: usize) {
    let enabled = COUNT_CURRENT_THREAD.try_with(Cell::get).unwrap_or(false);
    if enabled {
        let _ = ALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ = ALLOCATION_BYTES.try_with(|count| count.set(count.get().saturating_add(bytes as u64)));
        let allocated = ALLOCATION_BYTES.with(Cell::get);
        let released = DEALLOCATION_BYTES.with(Cell::get);
        PEAK_LIVE_BYTES.with(|peak| peak.set(peak.get().max(allocated.saturating_sub(released))));
    }
}

fn record_deallocation(bytes: usize) {
    let enabled = COUNT_CURRENT_THREAD.try_with(Cell::get).unwrap_or(false);
    if enabled {
        let _ = DEALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ = DEALLOCATION_BYTES.try_with(|count| count.set(count.get().saturating_add(bytes as u64)));
    }
}

// SAFETY: every method either returns null, which `GlobalAlloc` allows for a
// request the allocator cannot satisfy and which leaves a block `realloc` was
// given untouched, or hands its arguments to `System` unchanged and returns
// what `System` returns. So `System`'s allocations meet the `GlobalAlloc`
// contract and every pointer freed or resized came from `System`. Counting and
// refusing only touch const-initialized thread-local `Cell`s through
// `try_with`, which neither allocates nor re-enters the allocator, and counts
// saturate instead of overflowing, so no method can panic.
unsafe impl GlobalAlloc for ThreadCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if refused(layout.size()) {
            return ptr::null_mut();
        }
        record_allocation(layout.size());
        // SAFETY: This forwards the exact layout from the `GlobalAlloc` caller.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if refused(layout.size()) {
            return ptr::null_mut();
        }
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
        if refused(new_size) {
            return ptr::null_mut();
        }
        record_allocation(new_size);
        record_deallocation(layout.size());
        // SAFETY: This forwards the caller's allocation tuple unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

struct RefusalGuard {
    previous: usize,
}

impl Drop for RefusalGuard {
    fn drop(&mut self) {
        REFUSE_OVER_BYTES.with(|limit| limit.set(self.previous));
    }
}

/// Runs `run` with every allocation on this thread larger than `limit` bytes
/// refused, so a test shows on any machine that a fallible reservation
/// reports the failure. An infallible allocation over the limit aborts the
/// test process, as it would abort a game.
pub fn refusing_allocations_over<T>(limit: usize, run: impl FnOnce() -> T) -> T {
    let _guard = RefusalGuard {
        previous: REFUSE_OVER_BYTES.with(|current| current.replace(limit)),
    };
    run()
}

struct MeasurementGuard;

impl Drop for MeasurementGuard {
    fn drop(&mut self) {
        COUNT_CURRENT_THREAD.with(|enabled| enabled.set(false));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryOperations {
    pub allocations: u64,
    pub deallocations: u64,
    pub allocated_bytes: u64,
    pub deallocated_bytes: u64,
    pub peak_live_bytes: u64,
}

fn measured_during<T>(run: impl FnOnce() -> T) -> (T, MemoryOperations) {
    COUNT_CURRENT_THREAD.with(|enabled| {
        assert!(!enabled.replace(true), "allocation measurements cannot be nested");
    });
    ALLOCATION_COUNT.with(|count| count.set(0));
    DEALLOCATION_COUNT.with(|count| count.set(0));
    ALLOCATION_BYTES.with(|count| count.set(0));
    DEALLOCATION_BYTES.with(|count| count.set(0));
    PEAK_LIVE_BYTES.with(|count| count.set(0));
    let guard = MeasurementGuard;
    let result = run();
    drop(guard);
    let operations = MemoryOperations {
        allocations: ALLOCATION_COUNT.with(Cell::get),
        deallocations: DEALLOCATION_COUNT.with(Cell::get),
        allocated_bytes: ALLOCATION_BYTES.with(Cell::get),
        deallocated_bytes: DEALLOCATION_BYTES.with(Cell::get),
        peak_live_bytes: PEAK_LIVE_BYTES.with(Cell::get),
    };
    (result, operations)
}

pub fn memory_operations_during<T>(run: impl FnOnce() -> T) -> (T, MemoryOperations) {
    measured_during(run)
}

pub fn measure_memory_operations(run: impl FnOnce()) -> MemoryOperations {
    measured_during(run).1
}

pub fn allocations_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (result, operations) = measured_during(run);
    (result, operations.allocations as usize)
}

pub fn bytes_allocated_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (result, operations) = measured_during(run);
    (result, operations.allocated_bytes as usize)
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/counting_alloc.rs"]
mod tests;
