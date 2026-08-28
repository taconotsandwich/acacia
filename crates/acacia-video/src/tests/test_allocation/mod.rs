use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct MeasuringAllocator;

thread_local! {
    static MEASURING: Cell<bool> = const { Cell::new(false) };
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    static ALLOCATED_BYTES: Cell<u64> = const { Cell::new(0) };
}

fn record_allocation(bytes: usize) {
    let measuring = MEASURING.try_with(Cell::get).unwrap_or(false);
    if measuring {
        let _ = LARGEST.try_with(|largest| largest.set(largest.get().max(bytes)));
        let _ = ALLOCATED_BYTES.try_with(|allocated| {
            allocated.set(allocated.get().saturating_add(bytes as u64));
        });
    }
}

unsafe impl GlobalAlloc for MeasuringAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static TEST_ALLOCATOR: MeasuringAllocator = MeasuringAllocator;

struct MeasurementGuard;

impl Drop for MeasurementGuard {
    fn drop(&mut self) {
        MEASURING.with(|measuring| measuring.set(false));
    }
}

struct Measurement {
    largest: usize,
    allocated_bytes: u64,
}

fn measure<T>(run: impl FnOnce() -> T) -> (T, Measurement) {
    MEASURING.with(|measuring| {
        assert!(
            !measuring.replace(true),
            "allocation measurements cannot be nested"
        );
    });
    LARGEST.with(|largest| largest.set(0));
    ALLOCATED_BYTES.with(|allocated| allocated.set(0));
    let guard = MeasurementGuard;
    let output = run();
    drop(guard);
    let measurement = Measurement {
        largest: LARGEST.with(Cell::get),
        allocated_bytes: ALLOCATED_BYTES.with(Cell::get),
    };
    (output, measurement)
}

pub(crate) fn largest_allocation_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (output, measurement) = measure(run);
    (output, measurement.largest)
}

pub(crate) fn measure_allocated_bytes<T>(run: impl FnOnce() -> T) -> (T, u64) {
    let (output, measurement) = measure(run);
    (output, measurement.allocated_bytes)
}
