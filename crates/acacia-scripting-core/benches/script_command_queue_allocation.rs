use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

struct CountingAllocator;

static ALLOCATION_MEASUREMENT_ACTIVE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static COUNT_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<u64> = const { Cell::new(0) };
    static ALLOCATED_BYTES: Cell<u64> = const { Cell::new(0) };
}

fn record_allocation(bytes: usize) {
    if !ALLOCATION_MEASUREMENT_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let enabled = COUNT_ALLOCATIONS.try_with(Cell::get).unwrap_or(false);
    if !enabled {
        return;
    }
    let _ = ALLOCATION_COUNT.try_with(|count| count.set(count.get().saturating_add(1)));
    let _ = ALLOCATED_BYTES.try_with(|total| total.set(total.get().saturating_add(bytes as u64)));
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !pointer.is_null() {
            record_allocation(new_size);
        }
        pointer
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

#[derive(Clone, Copy, Debug)]
pub(super) struct AllocationSample {
    pub(super) count: u64,
    pub(super) bytes: u64,
}

pub(super) fn measure_allocations(run: impl FnOnce()) -> AllocationSample {
    COUNT_ALLOCATIONS.with(|enabled| {
        assert!(!enabled.replace(true));
        ALLOCATION_COUNT.set(0);
        ALLOCATED_BYTES.set(0);
        ALLOCATION_MEASUREMENT_ACTIVE.store(true, Ordering::Relaxed);
        run();
        ALLOCATION_MEASUREMENT_ACTIVE.store(false, Ordering::Relaxed);
        let sample = AllocationSample {
            count: ALLOCATION_COUNT.get(),
            bytes: ALLOCATED_BYTES.get(),
        };
        enabled.set(false);
        sample
    })
}
