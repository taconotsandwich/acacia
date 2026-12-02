//! Paged, slot-addressed arena for script fixed-size field storage.
//!
//! Each attached script stores its fixed-size fields in a fixed-size slot
//! inside one 128 KiB native page whose base address stays invariant for the
//! life of the process. Managed hosts receive compact `(page, word_offset,
//! len, generation)` coordinates instead of raw pointers and address slots
//! through cached page base pointers (native) or Wasm multi-memory copies (web).
//!
//! Dropping a script zeroes only its own slot header's generation and returns
//! the slot to a per-size freelist, so sibling scripts never invalidate.

use std::alloc::{Layout, alloc_zeroed};
use std::collections::BTreeMap;
use std::fmt;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, AtomicU16, AtomicU32, Ordering};

/// Size in bytes of one fixed-field arena page (128 KiB).
pub const FIXED_ARENA_PAGE_BYTES: usize = 131_072;

/// Maximum number of 128 KiB pages the fixed-field arena can allocate.
pub const FIXED_ARENA_MAX_PAGES: usize = 4_096;

/// Size in bytes of each slot alignment unit (one 64-bit word).
pub const FIXED_ARENA_WORD_BYTES: usize = 8;

/// Size in bytes of each slot's leading header (`[generation: u32, len: u32]`).
pub const FIXED_ARENA_SLOT_HEADER_BYTES: usize = 8;

const FIXED_ARENA_PAGE_WORDS: u16 = (FIXED_ARENA_PAGE_BYTES / FIXED_ARENA_WORD_BYTES) as u16;
const MAX_SLOT_PAYLOAD_BYTES: usize = FIXED_ARENA_PAGE_BYTES - FIXED_ARENA_SLOT_HEADER_BYTES;

/// Slot coordinates identifying one allocation inside [`FixedFieldArena`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FixedBlobSlot {
    pub page: u16,
    pub word_offset: u16,
    pub len: u32,
    pub generation: u32,
}

#[repr(C, align(8))]
struct SlotHeader {
    generation: AtomicU32,
    len: AtomicU32,
}

#[derive(Clone, Copy, Debug)]
struct FreeSlot {
    page: u16,
    word_offset: u16,
    next_generation: u32,
}

struct ArenaAllocator {
    allocated_pages: u16,
    active_page: u16,
    word_cursor: u16,
    freelists: BTreeMap<u16, Vec<FreeSlot>>,
}

impl ArenaAllocator {
    const fn new() -> Self {
        Self {
            allocated_pages: 0,
            active_page: 0,
            word_cursor: 0,
            freelists: BTreeMap::new(),
        }
    }

    fn allocate(&mut self, total_words: u16) -> (u16, u16, u32) {
        if let Some(list) = self.freelists.get_mut(&total_words)
            && let Some(free) = list.pop()
        {
            return (free.page, free.word_offset, free.next_generation);
        }

        let need_new_page = self.allocated_pages == 0
            || self
                .word_cursor
                .checked_add(total_words)
                .is_none_or(|end| end > FIXED_ARENA_PAGE_WORDS);
        if need_new_page {
            assert!(
                usize::from(self.allocated_pages) < FIXED_ARENA_MAX_PAGES,
                "fixed-field arena exceeded {FIXED_ARENA_MAX_PAGES} pages"
            );
            let page = self.allocated_pages;
            let layout = Layout::from_size_align(FIXED_ARENA_PAGE_BYTES, FIXED_ARENA_WORD_BYTES)
                .expect("fixed-field arena page layout is valid");
            // SAFETY: `layout` has non-zero size (128 KiB) and 8-byte alignment.
            let raw = unsafe { alloc_zeroed(layout) };
            assert!(!raw.is_null(), "fixed-field arena page allocation failed");
            PAGE_BASES[usize::from(page)].store(raw, Ordering::Release);
            self.allocated_pages += 1;
            self.active_page = page;
            self.word_cursor = 0;
            PAGE_COUNT.store(self.allocated_pages, Ordering::Release);
        }

        let word_offset = self.word_cursor;
        self.word_cursor += total_words;
        (self.active_page, word_offset, 1)
    }

    fn free(&mut self, page: u16, word_offset: u16, total_words: u16, generation: u32) {
        let next_generation = match generation.wrapping_add(1) {
            0 => 1,
            next => next,
        };
        self.freelists.entry(total_words).or_default().push(FreeSlot {
            page,
            word_offset,
            next_generation,
        });
    }
}

static PAGE_BASES: [AtomicPtr<u8>; FIXED_ARENA_MAX_PAGES] =
    [const { AtomicPtr::new(std::ptr::null_mut()) }; FIXED_ARENA_MAX_PAGES];
static PAGE_COUNT: AtomicU16 = AtomicU16::new(0);
static ARENA_ALLOCATOR: Mutex<ArenaAllocator> = Mutex::new(ArenaAllocator::new());

/// Returns the immutable base pointer of allocated arena page `page`, if allocated.
pub fn fixed_arena_page_base(page: u16) -> Option<*mut u8> {
    if usize::from(page) >= usize::from(PAGE_COUNT.load(Ordering::Acquire)) {
        return None;
    }
    NonNull::new(PAGE_BASES[usize::from(page)].load(Ordering::Acquire)).map(NonNull::as_ptr)
}

/// Exclusive ownership of one allocated slot in the fixed-field arena.
pub struct FixedFieldAllocation {
    slot_ptr: NonNull<u8>,
    page: u16,
    word_offset: u16,
    total_words: u16,
    len: usize,
    generation: u32,
}

// SAFETY: `FixedFieldAllocation` uniquely owns its slot payload bytes while alive.
// Managed hosts access slot bytes only on the script thread while the world is
// dispatched, never concurrently with Rust mutable borrows of the owning store.
unsafe impl Send for FixedFieldAllocation {}
// SAFETY: Shared references yield `&[u8]` strictly within the slot's exclusive payload.
unsafe impl Sync for FixedFieldAllocation {}

impl FixedFieldAllocation {
    /// Allocates an arena slot initialized with `bytes` and publishes a non-zero generation.
    pub fn new(bytes: Vec<u8>) -> Self {
        assert!(
            bytes.len() <= MAX_SLOT_PAYLOAD_BYTES,
            "fixed-field allocation of {} bytes exceeds {MAX_SLOT_PAYLOAD_BYTES}-byte page limit",
            bytes.len()
        );
        let payload_words = bytes.len().div_ceil(FIXED_ARENA_WORD_BYTES);
        let total_words = u16::try_from(1 + payload_words).expect("slot fits within one arena page");
        let len_u32 = u32::try_from(bytes.len()).expect("slot length fits in u32");

        let (page, word_offset, generation) = ARENA_ALLOCATOR
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .allocate(total_words);
        let page_base = fixed_arena_page_base(page).expect("newly allocated arena page must exist");
        // SAFETY: `word_offset + total_words <= FIXED_ARENA_PAGE_WORDS`, so this slot's
        // `total_words * 8` bytes lie strictly inside the 128 KiB page allocation.
        let slot_ptr = unsafe { page_base.add(usize::from(word_offset) * FIXED_ARENA_WORD_BYTES) };
        let header_ptr = slot_ptr.cast::<SlotHeader>();
        // SAFETY: `slot_ptr` is 8-byte aligned and uniquely allocated to this owner; we are
        // the sole writer before publishing `generation` with `Release`.
        unsafe {
            let payload_ptr = slot_ptr.add(FIXED_ARENA_SLOT_HEADER_BYTES);
            if !bytes.is_empty() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), payload_ptr, bytes.len());
            }
            let tail_bytes = payload_words * FIXED_ARENA_WORD_BYTES - bytes.len();
            if tail_bytes > 0 {
                std::ptr::write_bytes(payload_ptr.add(bytes.len()), 0, tail_bytes);
            }
            (*header_ptr).len.store(len_u32, Ordering::Relaxed);
            (*header_ptr).generation.store(generation, Ordering::Release);
        }

        Self {
            slot_ptr: NonNull::new(slot_ptr).expect("arena slot pointer is non-null"),
            page,
            word_offset,
            total_words,
            len: bytes.len(),
            generation,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the compact slot coordinates sent to managed hosts over the packet ABI.
    pub fn slot(&self) -> FixedBlobSlot {
        FixedBlobSlot {
            page: self.page,
            word_offset: self.word_offset,
            len: self.len as u32,
            generation: self.generation,
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `slot_ptr + 8` is within (or one past the end when `len == 0` of) the
        // allocated page and is exclusively owned by this `FixedFieldAllocation`.
        unsafe { std::slice::from_raw_parts(self.slot_ptr.as_ptr().add(FIXED_ARENA_SLOT_HEADER_BYTES), self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `&mut self` grants exclusive access to the `len` payload bytes at `slot_ptr + 8`.
        unsafe { std::slice::from_raw_parts_mut(self.slot_ptr.as_ptr().add(FIXED_ARENA_SLOT_HEADER_BYTES), self.len) }
    }
}

impl Clone for FixedFieldAllocation {
    fn clone(&self) -> Self {
        Self::new(self.as_slice().to_vec())
    }
}

impl fmt::Debug for FixedFieldAllocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("FixedFieldAllocation")
            .field(&self.as_slice())
            .finish()
    }
}

impl Drop for FixedFieldAllocation {
    fn drop(&mut self) {
        // SAFETY: `slot_ptr` points to the live slot header owned exclusively by `self`.
        let header = unsafe { &*self.slot_ptr.as_ptr().cast::<SlotHeader>() };
        header.generation.store(0, Ordering::Release);
        ARENA_ALLOCATOR
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .free(self.page, self.word_offset, self.total_words, self.generation);
    }
}

#[cfg(test)]
#[path = "tests/fixed_field_arena.rs"]
mod tests;
