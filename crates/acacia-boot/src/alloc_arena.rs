use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::mem::{size_of, MaybeUninit};
use core::ptr;

const NONE: usize = usize::MAX;
const FREE_HEADER_SIZE: usize = size_of::<FreeBlock>();
const ALLOC_HEADER_SIZE: usize = size_of::<Allocation>();

#[derive(Clone, Copy)]
struct FreeBlock {
    size: usize,
    next: usize,
}

#[derive(Clone, Copy)]
struct Allocation {
    start: usize,
    size: usize,
}

struct ArenaState {
    head: usize,
    initialized: bool,
}

impl ArenaState {
    const fn new() -> Self {
        Self {
            head: NONE,
            initialized: false,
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

    fn base(&self) -> *mut u8 {
        self.storage.get().cast::<MaybeUninit<u8>>().cast::<u8>()
    }

    unsafe fn read_free(&self, offset: usize) -> FreeBlock {
        // SAFETY: callers only pass offsets naming live in-arena free-list headers.
        unsafe { self.base().add(offset).cast::<FreeBlock>().read_unaligned() }
    }

    unsafe fn write_free(&self, offset: usize, block: FreeBlock) {
        // SAFETY: callers reserve enough in-arena space for this free-list header.
        unsafe {
            self.base()
                .add(offset)
                .cast::<FreeBlock>()
                .write_unaligned(block)
        };
    }

    unsafe fn read_allocation(&self, offset: usize) -> Allocation {
        // SAFETY: the offset is the header written immediately before a live allocation.
        unsafe {
            self.base()
                .add(offset)
                .cast::<Allocation>()
                .read_unaligned()
        }
    }

    unsafe fn write_allocation(&self, offset: usize, allocation: Allocation) {
        // SAFETY: the selected free block reserves this allocation-header range.
        unsafe {
            self.base()
                .add(offset)
                .cast::<Allocation>()
                .write_unaligned(allocation)
        };
    }

    unsafe fn initialize(&self, state: &mut ArenaState) {
        state.initialized = true;
        if N < FREE_HEADER_SIZE {
            return;
        }
        state.head = 0;
        // SAFETY: the whole arena is initially one free block large enough for its header.
        unsafe {
            self.write_free(
                0,
                FreeBlock {
                    size: N,
                    next: NONE,
                },
            )
        };
    }

    unsafe fn allocate_from(
        &self,
        state: &mut ArenaState,
        previous: usize,
        offset: usize,
        block: FreeBlock,
        layout: Layout,
    ) -> *mut u8 {
        let base_address = self.base() as usize;
        let Some(after_header) = base_address
            .checked_add(offset)
            .and_then(|address| address.checked_add(ALLOC_HEADER_SIZE))
        else {
            return ptr::null_mut();
        };
        let Some(user_address) = align_up(after_header, layout.align()) else {
            return ptr::null_mut();
        };
        let user_offset = user_address - base_address;
        let Some(end) = user_offset.checked_add(layout.size().max(1)) else {
            return ptr::null_mut();
        };
        let used = end - offset;
        if used > block.size {
            return ptr::null_mut();
        }

        let remainder = block.size - used;
        let allocation_size = if remainder >= FREE_HEADER_SIZE {
            let tail = offset + used;
            // SAFETY: the remainder is large enough and lies within the selected free block.
            unsafe {
                self.write_free(
                    tail,
                    FreeBlock {
                        size: remainder,
                        next: block.next,
                    },
                )
            };
            self.replace_link(state, previous, tail);
            used
        } else {
            self.replace_link(state, previous, block.next);
            block.size
        };

        let header = user_offset - ALLOC_HEADER_SIZE;
        // SAFETY: the allocation header is inside the bytes removed from the free block.
        unsafe {
            self.write_allocation(
                header,
                Allocation {
                    start: offset,
                    size: allocation_size,
                },
            )
        };
        // SAFETY: user_offset was calculated within the selected in-arena free block.
        unsafe { self.base().add(user_offset) }
    }

    fn replace_link(&self, state: &mut ArenaState, previous: usize, next: usize) {
        if previous == NONE {
            state.head = next;
            return;
        }
        // SAFETY: previous is a live free-list node held under the arena mutex.
        let mut block = unsafe { self.read_free(previous) };
        block.next = next;
        // SAFETY: updating the link preserves the existing free block's bounds.
        unsafe { self.write_free(previous, block) };
    }

    unsafe fn insert_free(&self, state: &mut ArenaState, start: usize, size: usize) {
        let mut previous = NONE;
        let mut next = state.head;
        while next != NONE && next < start {
            previous = next;
            // SAFETY: next is a live free-list node held under the arena mutex.
            next = unsafe { self.read_free(next) }.next;
        }

        let mut merged_size = size;
        let mut merged_next = next;
        if next != NONE && start + merged_size == next {
            // SAFETY: next is the adjacent live free-list node.
            let next_block = unsafe { self.read_free(next) };
            merged_size += next_block.size;
            merged_next = next_block.next;
        }

        if previous != NONE {
            // SAFETY: previous is the live free-list node preceding this allocation.
            let mut previous_block = unsafe { self.read_free(previous) };
            if previous + previous_block.size == start {
                previous_block.size += merged_size;
                previous_block.next = merged_next;
                // SAFETY: the combined block exactly covers adjacent free regions.
                unsafe { self.write_free(previous, previous_block) };
                return;
            }
        }

        // SAFETY: a deallocated range is large enough to hold a free-list header.
        unsafe {
            self.write_free(
                start,
                FreeBlock {
                    size: merged_size,
                    next: merged_next,
                },
            )
        };
        self.replace_link(state, previous, start);
    }
}

impl<const N: usize> Default for ArenaAllocator<N> {
    fn default() -> Self {
        Self::new()
    }
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value
        .checked_add(alignment - 1)
        .map(|address| address & !(alignment - 1))
}

// SAFETY: every access to the arena's UnsafeCell is serialized by state.
unsafe impl<const N: usize> Sync for ArenaAllocator<N> {}

// SAFETY: returned regions are disjoint while live and deallocation requires the original layout.
unsafe impl<const N: usize> GlobalAlloc for ArenaAllocator<N> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let mut state = self.state.lock();
        if !state.initialized {
            // SAFETY: initialization runs once while holding the arena mutex.
            unsafe { self.initialize(&mut state) };
        }

        let mut previous = NONE;
        let mut current = state.head;
        while current != NONE {
            // SAFETY: current is a live free-list node held under the arena mutex.
            let block = unsafe { self.read_free(current) };
            // SAFETY: the candidate block and all list mutations are protected by the mutex.
            let allocation =
                unsafe { self.allocate_from(&mut state, previous, current, block, layout) };
            if !allocation.is_null() {
                return allocation;
            }
            previous = current;
            current = block.next;
        }
        ptr::null_mut()
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        let base_address = self.base() as usize;
        let header = ptr as usize - base_address - ALLOC_HEADER_SIZE;
        // SAFETY: GlobalAlloc requires ptr to name a live allocation returned by this arena.
        let allocation = unsafe { self.read_allocation(header) };
        let mut state = self.state.lock();
        // SAFETY: the allocation is no longer live and its recorded range belongs to this arena.
        unsafe { self.insert_free(&mut state, allocation.start, allocation.size) };
    }
}
