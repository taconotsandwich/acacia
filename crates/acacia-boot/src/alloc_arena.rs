use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::ptr;

use talc::{DefaultBinning, base::Talc, source::Manual};

struct ArenaState {
    allocator: Talc<Manual, DefaultBinning>,
    live_allocations: usize,
}

impl ArenaState {
    const fn new() -> Self {
        Self {
            allocator: Talc::new(Manual),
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
        if state.live_allocations == 0 {
            // An empty arena may have moved, even back to the same address.
            // Reclaim through fresh pointers instead of retaining provenance
            // from its previous backing storage.
            *state = ArenaState::new();
            let base = self.storage.get().cast::<u8>();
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
