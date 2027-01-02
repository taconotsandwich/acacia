use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Counts what each thread allocates and the bytes the process holds, once a
/// program installs it as its global allocator.
pub struct MeasuringAllocator;

thread_local! {
    static MEASURING: Cell<bool> = const { Cell::new(false) };
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static ALLOCATED_BYTES: Cell<u64> = const { Cell::new(0) };
}

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

fn record_allocation(bytes: usize) {
    let measuring = MEASURING.try_with(Cell::get).unwrap_or(false);
    if measuring {
        let _ = LARGEST.try_with(|largest| largest.set(largest.get().max(bytes)));
        let _ = ALLOCATED_BYTES.try_with(|allocated| {
            allocated.set(allocated.get().saturating_add(bytes as u64));
        });
    }
}

// SAFETY: Every method forwards its arguments unchanged to `System` and returns its result, so each
// block meets the `GlobalAlloc` contract and every pointer freed or resized came from `System`. The
// bookkeeping touches only const-initialized thread-local `Cell`s through `try_with`, with
// saturating adds, plus relaxed atomics that wrap, so it never allocates, re-enters the allocator,
// or panics.
unsafe impl GlobalAlloc for MeasuringAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller's `layout` is forwarded unchanged, so the non-zero-size
        // `GlobalAlloc::alloc` contract this method was called under is the one `System.alloc`
        // relies on.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: `System.alloc_zeroed` gets the same `layout` this method was called with, under
        // the identical non-zero-size contract; only a successful result is added to `LIVE_BYTES`.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: All blocks from this allocator come from `System`, so `ptr` is a live `System`
        // allocation made with this `layout`, as `System.dealloc` requires; the counter update
        // after it never touches `ptr`.
        unsafe { System.dealloc(ptr, layout) }
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        // SAFETY: `ptr` is a live `System` block allocated with `layout`, and the caller's
        // `GlobalAlloc::realloc` contract makes `new_size` non-zero and valid for `layout.align()`;
        // these exact arguments go to `System.realloc`.
        let pointer = unsafe { System.realloc(ptr, layout, new_size) };
        if !pointer.is_null() {
            if new_size >= layout.size() {
                LIVE_BYTES.fetch_add(new_size - layout.size(), Ordering::Relaxed);
            } else {
                LIVE_BYTES.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        pointer
    }
}

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: MeasuringAllocator = MeasuringAllocator;

#[cfg(any(test, feature = "counter-benchmarks"))]
struct MeasurementGuard;

#[cfg(any(test, feature = "counter-benchmarks"))]
impl Drop for MeasurementGuard {
    fn drop(&mut self) {
        MEASURING.with(|measuring| measuring.set(false));
    }
}

#[cfg(any(test, feature = "counter-benchmarks"))]
struct Measurement {
    #[cfg(test)]
    largest: usize,
    allocated_bytes: u64,
}

#[cfg(any(test, feature = "counter-benchmarks"))]
fn measure<T>(run: impl FnOnce() -> T) -> (T, Measurement) {
    MEASURING.with(|measuring| {
        assert!(!measuring.replace(true), "allocation measurements cannot be nested");
    });
    LARGEST.with(|largest| largest.set(0));
    ALLOCATED_BYTES.with(|allocated| allocated.set(0));
    let guard = MeasurementGuard;
    let output = run();
    drop(guard);
    let measurement = Measurement {
        #[cfg(test)]
        largest: LARGEST.with(Cell::get),
        allocated_bytes: ALLOCATED_BYTES.with(Cell::get),
    };
    (output, measurement)
}

#[cfg(test)]
pub(crate) fn largest_allocation_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (output, measurement) = measure(run);
    (output, measurement.largest)
}

#[cfg(any(test, feature = "counter-benchmarks"))]
pub(crate) fn measure_allocated_bytes<T>(run: impl FnOnce() -> T) -> (T, u64) {
    let (output, measurement) = measure(run);
    (output, measurement.allocated_bytes)
}

pub(crate) fn live_allocated_bytes() -> usize {
    LIVE_BYTES.load(Ordering::Relaxed)
}
