use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

pub struct ThreadCountingAllocator;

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
unsafe impl GlobalAlloc for ThreadCountingAllocator {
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
mod tests {
    use super::*;
    use std::hint::black_box;

    #[test]
    fn records_allocation_release_and_peak_live_bytes() {
        let operations = measure_memory_operations(|| {
            let first = black_box(Box::new(17_u32));
            let second = black_box(Box::new(29_u64));
            drop(first);
            drop(second);
        });
        assert_eq!(
            operations,
            MemoryOperations {
                allocations: 2,
                deallocations: 2,
                allocated_bytes: 12,
                deallocated_bytes: 12,
                peak_live_bytes: 12,
            }
        );
    }

    #[test]
    fn existing_measurements_preserve_closure_results() {
        let (value, count) = allocations_during(|| black_box(Box::new(41_u32)));
        assert_eq!((*value, count), (41, 1));
        drop(value);
        let (value, bytes) = bytes_allocated_during(|| black_box(Box::new(43_u64)));
        assert_eq!((*value, bytes), (43, 8));
    }

    #[test]
    fn panic_ends_measurement_on_the_thread() {
        let result = std::panic::catch_unwind(|| {
            measure_memory_operations(|| panic!("measurement interrupted"));
        });
        assert!(result.is_err());
        let operations = measure_memory_operations(|| drop(black_box(Box::new(47_u32))));
        assert_eq!((operations.allocations, operations.deallocations), (1, 1));
    }
}
