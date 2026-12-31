use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

// An allocation is counted before its pointer is handed out, and a free after
// its block went back. The thread that frees a block got its pointer from the
// one that allocated it, so the allocation's count happens before the free's.
// The frees are counted with `Release` and read first, with `Acquire`: whoever
// reads the count of a free then also reads the count of its allocation.
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);
static FREED_BYTES: AtomicU64 = AtomicU64::new(0);
static OMISSION_REASON: OnceLock<String> = OnceLock::new();

/// The system's allocator with a count of every request it granted to the
/// process, on any thread. A request the system refuses is not counted.
/// [`Heap::now`] reads the counts.
#[derive(Default)]
pub struct ProcessCountingAllocator;

impl ProcessCountingAllocator {
    pub const fn new() -> Self {
        Self
    }

    /// Returns whether `ProcessCountingAllocator` is installed as this
    /// process's `#[global_allocator]`.
    pub fn is_installed() -> bool {
        if ALLOCATIONS.load(Ordering::Relaxed) > 0 {
            return true;
        }
        let probe = std::hint::black_box(Vec::<u8>::with_capacity(1));
        drop(probe);
        ALLOCATIONS.load(Ordering::Relaxed) > 0
    }

    /// Record why the test worker image omitted `#[global_allocator]` (such as
    /// a plugin crate whose source matched `#[global_allocator]`), so
    /// allocation-budget failures report the exact crate and file.
    pub fn record_omission_reason(reason: impl Into<String>) {
        let _ = OMISSION_REASON.set(reason.into());
    }

    /// The omission reason recorded by the generated test worker entry, if any.
    pub fn omission_reason() -> Option<&'static str> {
        OMISSION_REASON.get().map(String::as_str)
    }
}

/// What the process asked of a [`ProcessCountingAllocator`] so far. Resizing a
/// block counts as a new block and a freed one, whether or not it moves.
///
/// The counts are read one after the other, not at one moment. What other
/// threads allocate meanwhile can make the blocks and bytes held a little too
/// high, never too low.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Heap {
    pub allocations: u64,
    pub allocated_bytes: u64,
    freed: u64,
    freed_bytes: u64,
}

impl Heap {
    pub fn now() -> Self {
        let freed = FREED.load(Ordering::Acquire);
        let freed_bytes = FREED_BYTES.load(Ordering::Acquire);
        Self {
            allocations: ALLOCATIONS.load(Ordering::Relaxed),
            allocated_bytes: ALLOCATED_BYTES.load(Ordering::Relaxed),
            freed,
            freed_bytes,
        }
    }

    pub fn from_counts(allocations: u64, allocated_bytes: u64) -> Self {
        Self {
            allocations,
            allocated_bytes,
            freed: 0,
            freed_bytes: 0,
        }
    }

    /// The blocks the process holds.
    pub fn held(&self) -> u64 {
        self.allocations - self.freed
    }

    /// The bytes the process holds.
    pub fn held_bytes(&self) -> u64 {
        self.allocated_bytes - self.freed_bytes
    }
}

fn count_allocation(bytes: usize) {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    ALLOCATED_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
}

fn count_free(bytes: usize) {
    FREED.fetch_add(1, Ordering::Release);
    FREED_BYTES.fetch_add(bytes as u64, Ordering::Release);
}

// SAFETY: every method hands its arguments to `System` unchanged and returns
// what `System` returns. So each block meets the `GlobalAlloc` contract, and
// every pointer freed or resized came from `System`. Counting only adds to
// atomics, which wrap around instead of overflowing, so it never allocates,
// re-enters the allocator or panics.
unsafe impl GlobalAlloc for ProcessCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: This forwards the exact layout from the `GlobalAlloc` caller.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            count_allocation(layout.size());
        }
        block
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: This forwards the exact layout from the `GlobalAlloc` caller.
        let block = unsafe { System.alloc_zeroed(layout) };
        if !block.is_null() {
            count_allocation(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: This forwards the pointer and layout from the caller unchanged.
        unsafe { System.dealloc(ptr, layout) };
        count_free(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: This forwards the caller's allocation tuple unchanged.
        let block = unsafe { System.realloc(ptr, layout, new_size) };
        if !block.is_null() {
            count_allocation(new_size);
            count_free(layout.size());
        }
        block
    }
}
