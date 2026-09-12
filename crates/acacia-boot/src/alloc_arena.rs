use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::ptr;

use talc::{base::Talc, source::Manual, DefaultBinning};

struct ArenaState {
    allocator: Talc<Manual, DefaultBinning>,
    base_address: usize,
    live_allocations: usize,
}

impl ArenaState {
    const fn new() -> Self {
        Self {
            allocator: Talc::new(Manual),
            base_address: 0,
            live_allocations: 0,
        }
    }
}

pub struct ArenaAllocator<const N: usize> {
    storage: UnsafeCell<[MaybeUninit<u8>; N]>,
    state: spin::Mutex<ArenaState>,
}

impl<const N: usize> ArenaAllocator<N> {
    pub const fn new() -> Self {
        Self {
            storage: UnsafeCell::new([MaybeUninit::uninit(); N]),
            state: spin::Mutex::new(ArenaState::new()),
        }
    }

    /// Fixed backing bytes, including allocator metadata and alignment overhead.
    pub const fn capacity(&self) -> usize {
        N
    }

    fn initialize(&self, state: &mut ArenaState) -> bool {
        let base = self.storage.get().cast::<u8>();
        if state.base_address != base.addr() {
            if state.live_allocations != 0 {
                return false;
            }
            // A completely freed local arena may move. Discard Talc's internal
            // pointers before claiming its backing at the new address. Static
            // global allocators take this path only once.
            *state = ArenaState::new();
            state.base_address = base.addr();
            // SAFETY: the mutex exclusively owns this fixed region, with no live
            // allocations. Manual never acquires memory from another source.
            return unsafe { state.allocator.claim(base, N) }.is_some();
        }
        state.allocator.is_metadata_established()
    }
}

impl<const N: usize> Default for ArenaAllocator<N> {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: allocator metadata and every mutation of unallocated storage are
// protected by state. As before, firmware must not allocate from an interrupt
// that can preempt the holder of this spinlock.
unsafe impl<const N: usize> Sync for ArenaAllocator<N> {}

// SAFETY: Talc returns disjoint regions inside storage. GlobalAlloc callers keep
// that backing alive and stable while allocations exist and return each pointer
// to its owning allocator with the original layout.
unsafe impl<const N: usize> GlobalAlloc for ArenaAllocator<N> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut state = self.state.lock();
        if !self.initialize(&mut state) {
            return ptr::null_mut();
        }
        // SAFETY: GlobalAlloc requires a nonzero layout. Initialization claimed
        // only storage, which stays exclusively managed by Talc under the lock.
        let allocation = unsafe { state.allocator.try_allocate(layout) };
        match allocation {
            Some(allocation) => {
                state.live_allocations += 1;
                allocation.as_ptr()
            }
            None => ptr::null_mut(),
        }
    }

    unsafe fn dealloc(&self, allocation: *mut u8, layout: Layout) {
        let mut state = self.state.lock();
        // SAFETY: GlobalAlloc requires a live allocation from this arena with
        // this layout. Its backing has therefore remained alive and stable.
        unsafe { state.allocator.deallocate(allocation, layout) };
        state.live_allocations -= 1;
    }
}
