use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub allocations: u64,
    pub allocated_bytes: u64,
    pub deallocations: u64,
    pub freed_bytes: u64,
}

thread_local! {
    static SAMPLE: Cell<Option<Sample>> = const { Cell::new(None) };
}

fn record(allocated: Option<usize>, freed: Option<usize>) {
    let _ = SAMPLE.try_with(|cell| {
        if let Some(mut sample) = cell.get() {
            if let Some(bytes) = allocated {
                sample.allocations += 1;
                sample.allocated_bytes += bytes as u64;
            }
            if let Some(bytes) = freed {
                sample.deallocations += 1;
                sample.freed_bytes += bytes as u64;
            }
            cell.set(Some(sample));
        }
    });
}

pub struct CountingAllocator;

// SAFETY: Each request is forwarded unchanged to `System` and its result returned as is, so
// every block meets the `GlobalAlloc` contract and every pointer freed or resized came from
// `System`. Counting touches only a constant-initialized thread-local `Cell` through `try_with`,
// so it never allocates, re-enters the allocator, or inspects the allocation, and its `u64`
// sums cannot realistically overflow and unwind out of the allocator.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` goes to `System.alloc` exactly as received, so the non-zero-size
        // `GlobalAlloc::alloc` contract this method was called under is the one `System` needs; the
        // result is returned unchanged.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record(Some(layout.size()), None);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller's `layout` is forwarded unchanged under the same non-zero-size
        // contract this method was called with, which is all `System.alloc_zeroed` requires.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record(Some(layout.size()), None);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: Every block this allocator hands out comes from `System`, so `pointer` and
        // `layout` describe a live `System` allocation; `record` runs only after the free and never
        // touches `pointer`.
        unsafe { System.dealloc(pointer, layout) };
        record(None, Some(layout.size()));
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `pointer` is a live `System` block allocated with `layout`, and the caller's
        // `GlobalAlloc::realloc` contract makes `new_size` non-zero and valid for `layout.align()`;
        // on a null result the old block stays live and is not recounted.
        let replacement = unsafe { System.realloc(pointer, layout, new_size) };
        if !replacement.is_null() {
            record(Some(new_size), Some(layout.size()));
        }
        replacement
    }
}

pub fn measure<T>(run: impl FnOnce() -> T) -> (T, Sample) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SAMPLE.set(None);
        }
    }
    assert!(SAMPLE.get().is_none(), "allocation samples cannot nest");
    SAMPLE.set(Some(Sample::default()));
    let reset = Reset;
    let result = run();
    let sample = SAMPLE.get().expect("active allocation sample");
    drop(reset);
    (result, sample)
}
