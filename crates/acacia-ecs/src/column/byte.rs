//! Storage for component rows registered by layout.
//!
//! The vector is over-reserved by `align - 1` bytes, and rows start at the
//! first aligned offset. That offset is recomputed after every reallocation.
//! Rows are handed out as byte slices; only the registered clone and drop glue
//! interpret their contents.

use std::alloc::Layout;
use std::any::Any;
use std::mem::MaybeUninit;
use std::slice;

use acacia_core::{CloneFn, ComponentTypeId, DropFn};

use super::{sealed, ComponentColumn};

/// Type-erased component rows stored in an aligned region of a byte vector.
///
/// # Invariants
///
/// - `buf.as_ptr().addr() + base` is a multiple of `item_layout.align()`, and
///   `base < item_layout.align()`.
/// - `buf.len() >= base + len * item_stride`. Before appending a row, the
///   buffer is truncated to that live end so bytes left by panicking drop glue
///   cannot shift the next row.
/// - `buf.capacity() >= item_layout.align()` from construction onward, so
///   empty columns and zero-sized rows still produce aligned empty slices.
pub(crate) struct ByteColumn {
    type_id: ComponentTypeId,
    item_layout: Layout,
    /// `item_layout.pad_to_align().size()`: the distance between row starts.
    item_stride: usize,
    drop_fn: Option<DropFn>,
    clone_fn: Option<CloneFn>,
    /// Row `i` occupies `buf[base + i * item_stride ..][..item_layout.size()]`.
    buf: Vec<u8>,
    /// Offset of row 0, aligned for `item_layout` relative to `buf.as_ptr()`.
    base: usize,
    len: usize,
}

impl ByteColumn {
    /// Create an empty byte column for the registered layout and glue.
    pub(crate) fn new(
        type_id: ComponentTypeId,
        item_layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
    ) -> Self {
        let item_stride = item_layout.pad_to_align().size();
        let mut buf = Vec::with_capacity(item_layout.align());
        let base = padding_for(buf.as_ptr(), item_layout.align());
        buf.resize(base, 0);
        Self {
            type_id,
            item_layout,
            item_stride,
            drop_fn,
            clone_fn,
            buf,
            base,
            len: 0,
        }
    }

    /// Produce a deep clone by invoking the registered clone glue per row.
    pub(crate) fn clone_from(&self) -> Self {
        assert!(
            self.clone_fn.is_some(),
            "ByteColumn::clone_from requires clone_fn to be set"
        );

        let mut cloned = Self::new(
            self.type_id,
            self.item_layout,
            self.drop_fn.clone(),
            self.clone_fn.clone(),
        );
        for index in 0..self.len {
            cloned.push_clone(self.row(index));
        }
        cloned
    }

    /// Append one row by copying its bytes.
    pub(crate) fn push_bytes(&mut self, bytes: &[u8]) {
        assert_eq!(
            bytes.len(),
            self.item_layout.size(),
            "byte row length does not match the column item size"
        );
        self.reserve_row();
        self.buf.extend_from_slice(bytes);
        self.buf
            .resize(self.base + (self.len + 1) * self.item_stride, 0);
        self.len += 1;
    }

    /// Push a new element by copying `item_layout.size()` bytes from `ptr`.
    ///
    /// # Safety
    ///
    /// `ptr` must point to a valid, fully-initialised value whose type matches
    /// the layout this column was constructed with. It must remain valid if
    /// this call grows the allocation and must not point into this column.
    /// The represented concrete type must be `Send + Sync + 'static`, and this
    /// column's layout, drop function, and clone function must all be valid
    /// for that same type and remain callable for every stored value's lifetime.
    /// For a non-`Copy` representation, ownership transfers into this column;
    /// the source must not be accessed or dropped after success or unwind and
    /// must not alias another owned value.
    pub(crate) unsafe fn push(&mut self, ptr: *const u8) {
        if self.item_layout.size() == 0 {
            self.push_bytes(&[]);
            return;
        }

        // SAFETY: the caller guarantees a readable source of exactly one row.
        let bytes = unsafe { slice::from_raw_parts(ptr, self.item_layout.size()) };
        self.push_bytes(bytes);
    }

    /// Return the bytes of the row at `index`.
    pub(crate) fn row(&self, index: usize) -> &[u8] {
        assert!(index < self.len, "index out of bounds");
        let start = self.base + index * self.item_stride;
        let row = &self.buf[start..start + self.item_layout.size()];
        debug_assert!(row.as_ptr().addr().is_multiple_of(self.item_layout.align()));
        row
    }

    /// Return the mutable bytes of the row at `index`.
    pub(crate) fn row_mut(&mut self, index: usize) -> &mut [u8] {
        assert!(index < self.len, "index out of bounds");
        let start = self.base + index * self.item_stride;
        let row = &mut self.buf[start..start + self.item_layout.size()];
        debug_assert!(row.as_ptr().addr().is_multiple_of(self.item_layout.align()));
        row
    }

    /// Remove a row, fill its gap with the last row, and run drop glue.
    pub(crate) fn swap_remove(&mut self, index: usize) {
        assert!(index < self.len, "index out of bounds");
        let last = self.len - 1;
        let size = self.item_layout.size();
        let stride = self.item_stride;

        if index != last {
            let (head, tail) = self.buf[self.base..].split_at_mut(last * stride);
            head[index * stride..][..size].swap_with_slice(&mut tail[..size]);
        }

        self.len = last;
        if let Some(drop_fn) = &self.drop_fn {
            let start = self.base + last * stride;
            // SAFETY: this aligned row holds the removed registered value and
            // is outside the live range before the glue runs.
            unsafe { drop_fn.call(&mut self.buf[start..start + size]) };
        }
        self.buf.truncate(self.base + last * stride);
    }

    /// Remove a row without calling drop glue after ownership was transferred.
    pub(crate) fn swap_remove_forget(&mut self, index: usize) {
        assert!(index < self.len, "index out of bounds");
        let last = self.len - 1;
        let size = self.item_layout.size();
        let stride = self.item_stride;

        if index != last {
            self.buf.copy_within(
                self.base + last * stride..self.base + last * stride + size,
                self.base + index * stride,
            );
        }

        self.len -= 1;
        self.buf.truncate(self.live_end());
    }

    /// Return the number of stored rows.
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Return whether the column has no rows.
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Return the aligned address of row zero.
    #[inline]
    pub(crate) fn data_ptr(&self) -> *const u8 {
        self.buf[self.base..].as_ptr()
    }

    /// Return the byte size of one row.
    #[inline]
    pub(crate) fn item_size(&self) -> usize {
        self.item_layout.size()
    }

    /// Return the padded byte stride between adjacent rows.
    #[inline]
    #[cfg(test)]
    pub(crate) fn item_stride(&self) -> usize {
        self.item_stride
    }

    /// Return whether `ptr` is the start address of a live row.
    pub(crate) fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        if self.is_empty() {
            return false;
        }
        if self.item_layout.size() == 0 {
            return ptr == self.data_ptr();
        }

        let offset = ptr.addr().wrapping_sub(self.data_ptr().addr());
        offset < self.len * self.item_stride && offset.is_multiple_of(self.item_stride)
    }

    /// Assert the byte-column representation invariants in tests.
    #[cfg(test)]
    pub(crate) fn assert_invariants(&self) {
        assert!(self.base < self.item_layout.align());
        assert!(self
            .data_ptr()
            .addr()
            .is_multiple_of(self.item_layout.align()));
        assert!(self.buf.capacity() >= self.item_layout.align());
        assert_eq!(self.buf.len(), self.live_end());
    }

    fn live_end(&self) -> usize {
        self.base + self.len * self.item_stride
    }

    /// Recompute the aligned base without reallocating.
    ///
    /// Callers guarantee capacity for `align - 1 + live` bytes.
    fn realign(&mut self) {
        let needed = padding_for(self.buf.as_ptr(), self.item_layout.align());
        if needed == self.base {
            return;
        }

        let live = self.len * self.item_stride;
        if needed > self.base {
            self.buf.resize(needed + live, 0);
            self.buf.copy_within(self.base..self.base + live, needed);
        } else {
            self.buf.copy_within(self.base..self.base + live, needed);
            self.buf.truncate(needed + live);
        }
        self.base = needed;
    }

    /// Reserve enough stable capacity for one appended row.
    fn reserve_row(&mut self) {
        self.buf.truncate(self.live_end());
        let want = self.item_layout.align() - 1 + (self.len + 1) * self.item_stride;
        if self.buf.capacity() < want {
            self.buf.reserve(want - self.buf.len());
        }
        self.realign();
    }

    /// Append one row through the registered clone glue.
    fn push_clone(&mut self, source: &[u8]) {
        self.reserve_row();
        let clone_fn = self
            .clone_fn
            .as_ref()
            .expect("ByteColumn::push_clone requires clone_fn to be set");
        let start = self.live_end();
        let size = self.item_layout.size();
        self.buf.resize(start + self.item_stride, 0);
        let destination = &mut self.buf[start..start + size];
        // SAFETY: source is a live aligned row of the same registration; the
        // destination is a fresh aligned row observed by no references.
        unsafe {
            clone_fn.call(
                source,
                slice::from_raw_parts_mut(destination.as_mut_ptr().cast::<MaybeUninit<u8>>(), size),
            )
        };
        self.len += 1;
    }
}

impl sealed::Sealed for ByteColumn {}

impl ComponentColumn for ByteColumn {
    fn component_type_id(&self) -> ComponentTypeId {
        self.type_id
    }

    fn len(&self) -> usize {
        ByteColumn::len(self)
    }

    fn is_empty(&self) -> bool {
        ByteColumn::is_empty(self)
    }

    fn data_ptr(&self) -> *const u8 {
        ByteColumn::data_ptr(self)
    }

    fn item_size(&self) -> usize {
        ByteColumn::item_size(self)
    }

    fn get(&self, index: usize) -> *const u8 {
        self.row(index).as_ptr()
    }

    fn get_mut(&mut self, index: usize) -> *mut u8 {
        self.row_mut(index).as_mut_ptr()
    }

    fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        ByteColumn::contains_element_ptr(self, ptr)
    }

    fn swap_remove(&mut self, index: usize) {
        ByteColumn::swap_remove(self, index);
    }

    fn swap_remove_forget(&mut self, index: usize) {
        ByteColumn::swap_remove_forget(self, index);
    }

    fn move_to(&mut self, index: usize, destination: &mut dyn ComponentColumn) {
        assert_eq!(
            self.component_type_id(),
            destination.component_type_id(),
            "cannot move between component columns with different type ids"
        );
        let destination = destination
            .as_any_mut()
            .downcast_mut::<Self>()
            .expect("matching raw component id resolved to a different column type");
        destination.push_bytes(self.row(index));
        self.swap_remove_forget(index);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl Drop for ByteColumn {
    fn drop(&mut self) {
        let was_panicking = std::thread::panicking();
        let live_len = std::mem::replace(&mut self.len, 0);
        let mut first_panic = None;

        if let Some(drop_fn) = self.drop_fn.take() {
            for index in 0..live_len {
                let start = self.base + index * self.item_stride;
                let row = &mut self.buf[start..start + self.item_layout.size()];
                // SAFETY: each row was live before the state-first length reset
                // and is dropped exactly once from aligned registered storage.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                    drop_fn.call(row);
                }));
                if first_panic.is_none() {
                    first_panic = result.err();
                }
            }
        }

        if !was_panicking {
            if let Some(payload) = first_panic {
                std::panic::resume_unwind(payload);
            }
        }
    }
}

fn padding_for(pointer: *const u8, align: usize) -> usize {
    (align - pointer.addr() % align) % align
}

#[cfg(test)]
#[path = "byte/tests.rs"]
mod split_tests;
