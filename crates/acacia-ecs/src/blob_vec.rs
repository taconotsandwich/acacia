use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::ptr::{self, NonNull};

/// Type-erased, contiguous, properly-aligned growable array.
///
/// `BlobVec` is the column storage backing archetype tables. It stores
/// elements of a single type whose layout and drop glue are provided at
/// construction time, allowing the ECS to work with components without
/// monomorphising storage.
///
/// # Safety invariants
///
/// - `data` is always valid for `capacity * item_stride` bytes,
///   aligned to `item_layout.align()`, except when `capacity == 0` or
///   when the stored type is a ZST (in which case `data` is dangling but
///   properly aligned).
/// - `item_stride` is `item_layout.pad_to_align().size()`, so every element
///   address is aligned even when `item_layout.size()` is not itself a
///   multiple of `item_layout.align()`.
/// - Elements at indices `0..len` are fully initialised and may have
///   `drop_fn` called on them.
pub struct BlobVec {
    item_layout: Layout,
    item_stride: usize,
    drop_fn: Option<unsafe fn(*mut u8)>,
    /// Optional clone function. Given a pointer to a source value, writes a
    /// clone of it to the destination pointer. Both pointers point to exactly
    /// `item_layout.size()` bytes. Required for `clone_from()`.
    clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
    data: NonNull<u8>,
    capacity: usize,
    len: usize,
}

// SAFETY: BlobVec exclusively owns its allocation. Every safe typed storage
// path requires the represented type to be Send + 'static, while type-erased
// registration and raw insertion carry the same obligation in their safety
// contracts. Moving a BlobVec therefore moves only Send values.
unsafe impl Send for BlobVec {}

// SAFETY: Every safe typed storage path requires the represented type to be
// Sync + 'static, while type-erased registration and raw insertion carry the same
// obligation in their safety contracts. Shared methods expose no safe mutable
// element access; dereferencing their raw pointers remains unsafe.
unsafe impl Sync for BlobVec {}

impl BlobVec {
    /// Create a new, empty `BlobVec` for elements with the given `item_layout`,
    /// optional `drop_fn`, and optional `clone_fn`.
    ///
    /// `drop_fn` must, when called with a pointer to a live element, drop that
    /// element in place without deallocating the pointed-to memory.
    ///
    /// `clone_fn`, when provided, must copy a clone of the value at `src` into
    /// the uninitialised memory at `dst`. Both pointers refer to exactly
    /// `item_layout.size()` bytes.
    pub fn new(
        item_layout: Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
    ) -> Self {
        let item_stride = item_layout.pad_to_align().size();
        if item_layout.size() == 0 {
            // ZST: use a properly aligned dangling pointer; capacity is
            // conceptually unbounded because pushes never allocate.
            Self {
                item_layout,
                item_stride,
                drop_fn,
                clone_fn,
                // SAFETY: align is always a non-zero power of two so the
                // resulting address is non-null.
                data: NonNull::new(item_layout.align() as *mut u8).unwrap_or(NonNull::dangling()),
                capacity: usize::MAX,
                len: 0,
            }
        } else {
            Self {
                item_layout,
                item_stride,
                drop_fn,
                clone_fn,
                data: NonNull::dangling(),
                capacity: 0,
                len: 0,
            }
        }
    }

    /// Return the stored `clone_fn`, if any.
    #[inline]
    pub fn clone_fn(&self) -> Option<unsafe fn(*const u8, *mut u8)> {
        self.clone_fn
    }

    /// Produce a deep clone of this `BlobVec` by invoking `clone_fn` on every
    /// element.
    ///
    /// # Panics
    ///
    /// Panics if `clone_fn` was not provided at construction time.
    pub fn clone_from(&self) -> Self {
        self.clone_fn
            .expect("BlobVec::clone_from requires clone_fn to be set");

        let mut new_vec = Self::new(self.item_layout, self.drop_fn, self.clone_fn);
        for i in 0..self.len {
            // SAFETY: Existing elements satisfy this vector's representation
            // invariant, and the new vector carries the same valid metadata.
            unsafe { new_vec.push_clone(self.ptr_at(i)) };
        }
        new_vec
    }

    /// Push a new element by copying `item_layout.size()` bytes from `ptr`.
    ///
    /// # Safety
    ///
    /// `ptr` must point to a valid, fully-initialised value whose type matches
    /// the layout this `BlobVec` was constructed with. It must remain valid if
    /// this call grows the allocation and must not point into this `BlobVec`.
    /// The represented concrete type must be `Send + Sync + 'static`, and this
    /// `BlobVec`'s layout, drop function, and clone function must all be valid
    /// for that same type and remain callable for every stored value's lifetime.
    /// For a non-`Copy` representation, ownership transfers into this `BlobVec`;
    /// the source must not be accessed or dropped after success or unwind and
    /// must not alias another owned value.
    pub unsafe fn push(&mut self, ptr: *const u8) {
        if self.item_layout.size() == 0 {
            // ZST: no data to copy, just record the presence.
            self.len += 1;
            return;
        }

        if self.len == self.capacity {
            self.grow(next_capacity(self.capacity));
        }

        let dst = self.ptr_at_mut(self.len);
        // SAFETY: caller guarantees `ptr` is valid for a read of
        // `item_layout.size()` bytes; `dst` is valid for a write of the same
        // count because we just ensured capacity.
        ptr::copy_nonoverlapping(ptr, dst, self.item_layout.size());
        self.len += 1;
    }

    /// Push an independently cloned element using this vector's `clone_fn`.
    ///
    /// # Safety
    ///
    /// `ptr` must point to a valid, fully initialized value whose type matches
    /// this vector's layout. It must remain valid if this call grows the
    /// allocation and must not point into this `BlobVec`. The represented type
    /// must be `Send + Sync + 'static`, and the layout, drop function, and clone
    /// function must all be valid for it and remain callable for every stored
    /// value's lifetime. The clone function must initialize one independently
    /// owned value in its destination.
    pub(crate) unsafe fn push_clone(&mut self, ptr: *const u8) {
        let clone_fn = self
            .clone_fn
            .expect("BlobVec::push_clone requires clone_fn to be set");

        if self.item_layout.size() == 0 {
            unsafe { clone_fn(ptr, self.data.as_ptr()) };
            self.len += 1;
            return;
        }

        if self.len == self.capacity {
            self.grow(next_capacity(self.capacity));
        }

        let dst = self.ptr_at_mut(self.len);
        unsafe { clone_fn(ptr, dst) };
        self.len += 1;
    }

    /// Remove the element at `index` by filling the gap with the last element,
    /// then dropping the removed value after it is outside the live range.
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn swap_remove(&mut self, index: usize) {
        assert!(index < self.len, "index out of bounds");

        if self.item_layout.size() == 0 {
            self.len -= 1;
            if let Some(drop_fn) = self.drop_fn {
                // SAFETY: `data` is an aligned dangling pointer for this ZST,
                // and one logical element was just removed from the live range.
                unsafe { drop_fn(self.data.as_ptr()) };
            }
            return;
        }

        let last = self.len - 1;
        if index != last {
            let target = self.ptr_at_mut(index);
            let removed = self.ptr_at_mut(last);
            // SAFETY: `target` and `removed` are both valid, non-overlapping
            // (different indices within the allocation) regions of
            // `item_layout.size()` bytes.
            unsafe {
                ptr::swap_nonoverlapping(target, removed, self.item_layout.size());
            }
        }

        self.len = last;
        if let Some(drop_fn) = self.drop_fn {
            let removed = self.ptr_at_mut(last);
            // SAFETY: `removed` holds the removed value immediately beyond the
            // live range, so a panicking destructor cannot leave it live.
            unsafe { drop_fn(removed) };
        }
    }

    /// Remove the element at `index` by moving the last element into the gap
    /// WITHOUT calling `drop_fn`. The caller has already transferred ownership
    /// of the removed bytes (e.g. by copying them into a new archetype).
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn swap_remove_forget(&mut self, index: usize) {
        assert!(index < self.len, "index out of bounds");

        if self.item_layout.size() == 0 {
            self.len -= 1;
            return;
        }

        let last = self.len - 1;

        if index != last {
            let src = self.ptr_at_mut(last);
            let dst = self.ptr_at_mut(index);
            // SAFETY: `src` and `dst` are both valid, non-overlapping
            // regions of `item_layout.size()` bytes.
            unsafe {
                ptr::copy_nonoverlapping(src, dst, self.item_layout.size());
            }
        }

        self.len -= 1;
    }

    /// Return a raw pointer to the element at `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn get(&self, index: usize) -> *const u8 {
        assert!(index < self.len, "index out of bounds");

        if self.item_layout.size() == 0 {
            // SAFETY: dangling but aligned pointer is the convention for ZSTs.
            return self.data.as_ptr();
        }

        self.ptr_at(index)
    }

    /// Return a raw mutable pointer to the element at `index`.
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn get_mut(&mut self, index: usize) -> *mut u8 {
        assert!(index < self.len, "index out of bounds");

        if self.item_layout.size() == 0 {
            return self.data.as_ptr();
        }

        self.ptr_at_mut(index)
    }

    /// Return the number of elements currently stored.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` if no elements are stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Return a raw pointer to the base of the contiguous data array.
    #[inline]
    pub fn data_ptr(&self) -> *const u8 {
        self.data.as_ptr()
    }

    /// Return the byte size of a single element.
    #[inline]
    pub fn item_size(&self) -> usize {
        self.item_layout.size()
    }

    /// Return the padded byte stride between adjacent elements.
    #[inline]
    pub fn item_stride(&self) -> usize {
        self.item_stride
    }

    /// Return whether `ptr` is the start address of a live element.
    pub(crate) fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        if self.is_empty() {
            return false;
        }
        if self.item_layout.size() == 0 {
            return ptr == self.data.as_ptr();
        }

        let offset = (ptr as usize).wrapping_sub(self.data.as_ptr() as usize);
        offset < self.len * self.item_stride && offset.is_multiple_of(self.item_stride)
    }

    // --- private helpers ---

    /// Compute the byte offset of element `index` and return a const pointer.
    #[inline]
    fn ptr_at(&self, index: usize) -> *const u8 {
        // SAFETY: `index < len <= capacity`, so the offset is within the
        // allocation.
        unsafe { self.data.as_ptr().add(index * self.item_stride) }
    }

    /// Compute the byte offset of element `index` and return a mutable pointer.
    #[inline]
    fn ptr_at_mut(&mut self, index: usize) -> *mut u8 {
        // SAFETY: same reasoning as `ptr_at`.
        unsafe { self.data.as_ptr().add(index * self.item_stride) }
    }

    /// Grow the allocation to hold at least `new_capacity` elements.
    ///
    /// We always allocate a fresh buffer and copy, rather than relying on
    /// `realloc`, because `realloc` does not guarantee alignment for
    /// over-aligned types.
    fn grow(&mut self, new_capacity: usize) {
        debug_assert!(self.item_layout.size() > 0, "grow called on ZST BlobVec");
        debug_assert!(new_capacity > self.capacity);

        let new_layout = array_layout(self.item_layout, self.item_stride, new_capacity);

        // SAFETY: `new_layout.size() > 0` because `item_layout.size() > 0`
        // and `new_capacity > 0`.
        let new_ptr = unsafe { alloc(new_layout) };
        if new_ptr.is_null() {
            handle_alloc_error(new_layout);
        }

        if self.capacity > 0 {
            let old_layout = array_layout(self.item_layout, self.item_stride, self.capacity);
            // SAFETY: `self.data` points to a live allocation of `old_layout`,
            // and `new_ptr` is a fresh allocation large enough to hold all
            // current elements.
            unsafe {
                for i in 0..self.len {
                    ptr::copy_nonoverlapping(
                        self.data.as_ptr().add(i * self.item_stride),
                        new_ptr.add(i * self.item_stride),
                        self.item_layout.size(),
                    );
                }
                dealloc(self.data.as_ptr(), old_layout);
            }
        }

        // SAFETY: `alloc` returned a non-null pointer (checked above).
        self.data = unsafe { NonNull::new_unchecked(new_ptr) };
        self.capacity = new_capacity;
    }
}

impl Drop for BlobVec {
    fn drop(&mut self) {
        let was_panicking = std::thread::panicking();
        let live_len = std::mem::replace(&mut self.len, 0);
        let mut first_panic = None;

        // Remove every element from the live range before invoking user drop
        // glue, then complete the remaining drops even if one unwinds.
        if let Some(drop_fn) = self.drop_fn {
            if self.item_layout.size() == 0 {
                for _ in 0..live_len {
                    // SAFETY: `data` is an aligned dangling pointer for this
                    // ZST, and each removed logical element is dropped once.
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                            drop_fn(self.data.as_ptr());
                        }));
                    if first_panic.is_none() {
                        first_panic = result.err();
                    }
                }
            } else {
                for i in 0..live_len {
                    let ptr = self.ptr_at_mut(i);
                    // SAFETY: element `i` was live and initialised before the
                    // state-first length reset and is dropped exactly once.
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                            drop_fn(ptr);
                        }));
                    if first_panic.is_none() {
                        first_panic = result.err();
                    }
                }
            }
        }

        // Release the allocation.
        if self.item_layout.size() > 0 && self.capacity > 0 {
            let layout = array_layout(self.item_layout, self.item_stride, self.capacity);
            // SAFETY: `self.data` points to a live allocation of `layout`.
            unsafe { dealloc(self.data.as_ptr(), layout) };
            self.capacity = 0;
        }

        if !was_panicking {
            if let Some(payload) = first_panic {
                std::panic::resume_unwind(payload);
            }
        }
    }
}

/// Compute the `Layout` for an array of `count` elements with the given
/// element layout.
///
/// # Panics
///
/// Panics on arithmetic overflow (only reachable with absurdly large counts).
fn array_layout(element: Layout, stride: usize, count: usize) -> Layout {
    let size = stride
        .checked_mul(count)
        .expect("BlobVec allocation size overflow");
    Layout::from_size_align(size, element.align()).expect("BlobVec allocation layout overflow")
}

fn next_capacity(capacity: usize) -> usize {
    if capacity == 0 {
        4
    } else {
        capacity.checked_mul(2).expect("BlobVec capacity overflow")
    }
}

#[cfg(test)]
#[path = "blob_vec/tests.rs"]
mod split_tests;
