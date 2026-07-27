use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

struct CountingAllocator;

thread_local! {
    static COUNT_CURRENT_THREAD: Cell<bool> = const { Cell::new(false) };
}

static ALLOCATION_COUNT: AtomicU64 = AtomicU64::new(0);

fn record_allocation() {
    let enabled = COUNT_CURRENT_THREAD.try_with(Cell::get).unwrap_or(false);
    if enabled {
        ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation();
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

pub(crate) fn measure_allocations(run: impl FnOnce()) -> u64 {
    COUNT_CURRENT_THREAD.with(|enabled| {
        assert!(
            !enabled.replace(true),
            "allocation measurements cannot be nested"
        );
    });
    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    let guard = MeasurementGuard;
    run();
    drop(guard);
    ALLOCATION_COUNT.load(Ordering::Relaxed)
}
