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

// SAFETY: BlobVec owns its allocation exclusively; no shared mutable access.
unsafe impl Send for BlobVec {}

// SAFETY: Shared references to BlobVec only yield shared references to the
// contained bytes; no interior mutability is exposed.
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
        let clone_fn = self
            .clone_fn
            .expect("BlobVec::clone_from requires clone_fn to be set");

        let mut new_vec = Self::new(self.item_layout, self.drop_fn, self.clone_fn);

        if self.item_layout.size() == 0 {
            for _ in 0..self.len {
                // SAFETY: the dangling pointers are aligned for this ZST, and
                // `clone_fn` owns any type-specific clone semantics.
                unsafe {
                    clone_fn(self.data.as_ptr(), new_vec.data.as_ptr());
                }
                new_vec.len += 1;
            }
            return new_vec;
        }

        for i in 0..self.len {
            if new_vec.len == new_vec.capacity {
                new_vec.grow(next_capacity(new_vec.capacity));
            }
            // SAFETY:
            // - `src` points to a fully initialised element at index `i`.
            // - `dst` points to uninitialised memory inside a live allocation
            //   (capacity was just ensured above).
            // - `clone_fn` is guaranteed by the caller (via construction) to
            //   write a valid clone into `dst`.
            unsafe {
                let src = self.ptr_at(i);
                let dst = new_vec.ptr_at_mut(new_vec.len);
                clone_fn(src, dst);
            }
            new_vec.len += 1;
        }

        new_vec
    }

    /// Push a new element by copying `item_layout.size()` bytes from `ptr`.
    ///
    /// # Safety
    ///
    /// `ptr` must point to a valid, fully-initialised value whose type matches
    /// the layout this `BlobVec` was constructed with.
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

    /// Remove the element at `index` by dropping it in place, then filling the
    /// gap with the last element (swap-remove).
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn swap_remove(&mut self, index: usize) {
        assert!(index < self.len, "index out of bounds");

        if self.item_layout.size() == 0 {
            if let Some(drop_fn) = self.drop_fn {
                // SAFETY: `data` is an aligned dangling pointer for this ZST,
                // and the element at `index` is logically live.
                unsafe { drop_fn(self.data.as_ptr()) };
            }
            self.len -= 1;
            return;
        }

        let last = self.len - 1;

        // SAFETY: `index < len`, so `ptr_at_mut(index)` is within the
        // initialised region.
        let target = self.ptr_at_mut(index);

        if let Some(drop_fn) = self.drop_fn {
            // SAFETY: `target` points to a live, initialised element that
            // `drop_fn` is designed to drop in place.
            unsafe { drop_fn(target) };
        }

        if index != last {
            let src = self.ptr_at_mut(last);
            // SAFETY: `src` and `target` are both valid, non-overlapping
            // (different indices within the allocation) regions of
            // `item_layout.size()` bytes.
            unsafe {
                ptr::copy_nonoverlapping(src, target, self.item_layout.size());
            }
        }

        self.len -= 1;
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
        // Drop all live elements.
        if let Some(drop_fn) = self.drop_fn {
            if self.item_layout.size() == 0 {
                for _ in 0..self.len {
                    // SAFETY: `data` is an aligned dangling pointer for this
                    // ZST, and each logical element is dropped exactly once.
                    unsafe { drop_fn(self.data.as_ptr()) };
                }
            } else {
                for i in 0..self.len {
                    let ptr = self.ptr_at_mut(i);
                    // SAFETY: element at `i` is live and initialised; we are
                    // dropping each element exactly once.
                    unsafe { drop_fn(ptr) };
                }
            }
        }

        // Release the allocation.
        if self.item_layout.size() > 0 && self.capacity > 0 {
            let layout = array_layout(self.item_layout, self.item_stride, self.capacity);
            // SAFETY: `self.data` points to a live allocation of `layout`.
            unsafe { dealloc(self.data.as_ptr(), layout) };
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

// -------------------------------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn blob_vec_for<T: 'static>() -> BlobVec {
        let drop_fn: Option<unsafe fn(*mut u8)> = if std::mem::needs_drop::<T>() {
            Some(|ptr: *mut u8| unsafe { ptr::drop_in_place(ptr as *mut T) })
        } else {
            None
        };
        BlobVec::new(Layout::new::<T>(), drop_fn, None)
    }

    fn cloneable_blob_vec_for<T: Clone + 'static>() -> BlobVec {
        let drop_fn: Option<unsafe fn(*mut u8)> = if std::mem::needs_drop::<T>() {
            Some(|ptr: *mut u8| unsafe { ptr::drop_in_place(ptr as *mut T) })
        } else {
            None
        };
        let clone_fn: unsafe fn(*const u8, *mut u8) = |src, dst| unsafe {
            ptr::write(dst as *mut T, (*(src as *const T)).clone());
        };
        BlobVec::new(Layout::new::<T>(), drop_fn, Some(clone_fn))
    }

    unsafe fn push_val<T>(vec: &mut BlobVec, val: &T) {
        vec.push(val as *const T as *const u8);
    }

    unsafe fn get_val<T: Copy>(vec: &BlobVec, index: usize) -> T {
        let ptr = vec.get(index);
        ptr::read(ptr as *const T)
    }

    // --- push_and_get_roundtrip ---

    #[test]
    fn push_and_get_roundtrip() {
        let mut v = blob_vec_for::<u32>();
        let values: [u32; 5] = [10, 20, 30, 40, 50];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }
            for (i, expected) in values.iter().enumerate() {
                assert_eq!(get_val::<u32>(&v, i), *expected);
            }
        }
        assert_eq!(v.len(), 5);
    }

    // --- push_multiple_types ---

    #[test]
    fn push_multiple_types_f64() {
        let mut v = blob_vec_for::<f64>();
        let values: [f64; 3] = [1.1, 2.2, 3.3];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }
            for (i, expected) in values.iter().enumerate() {
                let got = get_val::<f64>(&v, i);
                assert!((got - expected).abs() < f64::EPSILON);
            }
        }
    }

    #[test]
    fn push_multiple_types_large_array() {
        let mut v = blob_vec_for::<[u8; 64]>();
        let a: [u8; 64] = {
            let mut arr = [0u8; 64];
            for (i, b) in arr.iter_mut().enumerate() {
                *b = i as u8;
            }
            arr
        };
        let b: [u8; 64] = [0xAB; 64];

        unsafe {
            push_val(&mut v, &a);
            push_val(&mut v, &b);
            assert_eq!(get_val::<[u8; 64]>(&v, 0), a);
            assert_eq!(get_val::<[u8; 64]>(&v, 1), b);
        }
    }

    // --- swap_remove_middle ---

    #[test]
    fn swap_remove_middle() {
        let mut v = blob_vec_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
            // Remove index 1 (value 2); value 3 should move to index 1.
            v.swap_remove(1);
            assert_eq!(v.len(), 2);
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 3);
        }
    }

    // --- swap_remove_last ---

    #[test]
    fn swap_remove_last() {
        let mut v = blob_vec_for::<u32>();

        unsafe {
            push_val(&mut v, &10u32);
            push_val(&mut v, &20u32);
            push_val(&mut v, &30u32);
            v.swap_remove(2);
            assert_eq!(v.len(), 2);
            assert_eq!(get_val::<u32>(&v, 0), 10);
            assert_eq!(get_val::<u32>(&v, 1), 20);
        }
    }

    // --- swap_remove_single ---

    #[test]
    fn swap_remove_single() {
        let mut v = blob_vec_for::<u32>();

        unsafe {
            push_val(&mut v, &42u32);
            v.swap_remove(0);
        }
        assert!(v.is_empty());
    }

    // --- drop_called ---

    struct DropCounter {
        counter: Arc<AtomicUsize>,
    }

    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn drop_called() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = blob_vec_for::<DropCounter>();

        unsafe {
            for _ in 0..5 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                // Prevent item's own destructor from running; BlobVec now owns it.
                std::mem::forget(item);
            }
        }

        assert_eq!(counter.load(Ordering::SeqCst), 0);
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 5);
    }

    // --- drop_on_swap_remove ---

    #[test]
    fn drop_on_swap_remove() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = blob_vec_for::<DropCounter>();

        unsafe {
            for _ in 0..3 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                std::mem::forget(item);
            }

            // swap_remove index 0: drops element 0, moves element 2 to index 0.
            v.swap_remove(0);
        }

        // Exactly one drop should have fired (the removed element, not the moved one).
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        // Dropping the BlobVec should drop the remaining two elements.
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
    }

    // --- alignment_respected ---

    #[repr(align(16))]
    #[derive(Clone, Copy, PartialEq, Debug)]
    struct Align16 {
        x: u64,
        y: u64,
    }

    #[test]
    fn alignment_respected() {
        let mut v = blob_vec_for::<Align16>();

        let values = [
            Align16 { x: 1, y: 2 },
            Align16 { x: 3, y: 4 },
            Align16 { x: 5, y: 6 },
        ];

        unsafe {
            for val in &values {
                push_val(&mut v, val);
            }

            for (i, expected) in values.iter().enumerate() {
                let ptr = v.get(i);
                // Verify pointer alignment.
                assert_eq!(ptr as usize % 16, 0, "element {i} is not 16-byte aligned");
                assert_eq!(get_val::<Align16>(&v, i), *expected);
            }
        }
    }

    #[test]
    fn non_padded_layout_uses_aligned_stride() {
        let layout = Layout::from_size_align(97, 16).unwrap();
        let mut v = BlobVec::new(layout, None, None);

        let src_layout = Layout::from_size_align(97, 16).unwrap();
        let src = unsafe { alloc(src_layout) };
        assert!(!src.is_null());

        unsafe {
            for n in 0..6 {
                for i in 0..97 {
                    *src.add(i) = (n * 17 + i) as u8;
                }
                v.push(src);
            }
            dealloc(src, src_layout);

            assert_eq!(v.item_size(), 97);
            assert_eq!(v.item_stride(), 112);

            for index in 0..6 {
                let ptr = v.get(index);
                assert_eq!(
                    ptr as usize % 16,
                    0,
                    "element {index} is not 16-byte aligned"
                );
            }
            assert_eq!(*v.get(0), 0);
            assert_eq!(*v.get(0).add(96), 96);
            assert_eq!(*v.get(5), 85);
            assert_eq!(*v.get(5).add(96), 181);

            v.swap_remove(1);
            assert_eq!(v.len(), 5);
            assert_eq!(v.get(1) as usize % 16, 0);
            assert_eq!(*v.get(1), 85);
            assert_eq!(*v.get(1).add(96), 181);

            v.swap_remove_forget(0);
            assert_eq!(v.len(), 4);
            assert_eq!(v.get(0) as usize % 16, 0);
        }
    }

    // --- zst_support ---

    #[derive(Clone, Copy)]
    struct Zst;

    #[test]
    fn zst_support() {
        let mut v = blob_vec_for::<Zst>();

        assert!(v.is_empty());

        unsafe {
            let zst = Zst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove(1);
        assert_eq!(v.len(), 2);

        v.swap_remove(0);
        v.swap_remove(0);
        assert!(v.is_empty());
    }

    struct DropZst;

    impl Drop for DropZst {
        fn drop(&mut self) {
            ZST_DROP_COUNT.fetch_add(1, Ordering::SeqCst);
        }
    }

    static ZST_DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn zst_drop_called_for_each_logical_element() {
        ZST_DROP_COUNT.store(0, Ordering::SeqCst);
        let mut v = blob_vec_for::<DropZst>();

        unsafe {
            let zst = DropZst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            std::mem::forget(zst);
        }

        v.swap_remove(1);
        assert_eq!(ZST_DROP_COUNT.load(Ordering::SeqCst), 1);

        drop(v);
        assert_eq!(ZST_DROP_COUNT.load(Ordering::SeqCst), 3);
    }

    #[derive(Default)]
    struct CloneZst;

    impl Clone for CloneZst {
        fn clone(&self) -> Self {
            ZST_CLONE_COUNT.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }

    static ZST_CLONE_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn zst_clone_invokes_clone_fn_per_element() {
        ZST_CLONE_COUNT.store(0, Ordering::SeqCst);
        let mut v = cloneable_blob_vec_for::<CloneZst>();

        unsafe {
            let zst = CloneZst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
        }

        let cloned = v.clone_from();
        assert_eq!(cloned.len(), 3);
        assert_eq!(ZST_CLONE_COUNT.load(Ordering::SeqCst), 3);
    }

    // --- swap_remove_forget_moves_last ---

    #[test]
    fn swap_remove_forget_moves_last() {
        let mut v = blob_vec_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
        }

        // Forget index 1 (value 2); value 3 should move to index 1.
        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
        unsafe {
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 3);
        }
    }

    // --- swap_remove_forget_does_not_drop ---

    #[test]
    fn swap_remove_forget_does_not_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut v = blob_vec_for::<DropCounter>();

        unsafe {
            for _ in 0..3 {
                let item = DropCounter {
                    counter: counter.clone(),
                };
                push_val(&mut v, &item);
                std::mem::forget(item);
            }
        }

        // swap_remove_forget should NOT invoke drop_fn.
        v.swap_remove_forget(0);
        assert_eq!(counter.load(Ordering::SeqCst), 0);

        // Dropping the BlobVec should drop the remaining two elements.
        drop(v);
        assert_eq!(counter.load(Ordering::SeqCst), 2);
    }

    // --- swap_remove_forget_last_element ---

    #[test]
    fn swap_remove_forget_last_element() {
        let mut v = blob_vec_for::<u32>();

        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
            push_val(&mut v, &3u32);
        }

        // Forget the last element; no copy needed.
        v.swap_remove_forget(2);
        assert_eq!(v.len(), 2);
        unsafe {
            assert_eq!(get_val::<u32>(&v, 0), 1);
            assert_eq!(get_val::<u32>(&v, 1), 2);
        }
    }

    // --- swap_remove_forget_zst ---

    #[test]
    fn swap_remove_forget_zst() {
        let mut v = blob_vec_for::<Zst>();

        unsafe {
            let zst = Zst;
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
            push_val(&mut v, &zst);
        }
        assert_eq!(v.len(), 3);

        v.swap_remove_forget(1);
        assert_eq!(v.len(), 2);
    }

    // --- swap_remove_out_of_bounds (panic test) ---

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn swap_remove_out_of_bounds() {
        let mut v = blob_vec_for::<u32>();
        unsafe {
            push_val(&mut v, &1u32);
            push_val(&mut v, &2u32);
        }
        v.swap_remove(2);
    }
}

// --- proptest_tests module ---

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    fn blob_vec_for_u32() -> BlobVec {
        BlobVec::new(std::alloc::Layout::new::<u32>(), None, None)
    }

    proptest! {
        #[test]
        fn push_swap_remove_len_lte_capacity(
            ops in proptest::collection::vec(0u8..2, 0..64usize),
        ) {
            let mut v = blob_vec_for_u32();
            let mut logical_len: usize = 0;

            for op in ops {
                if op == 0 {
                    let val: u32 = 42;
                    unsafe { v.push(&val as *const u32 as *const u8) };
                    logical_len += 1;
                } else if logical_len > 0 {
                    v.swap_remove(0);
                    logical_len -= 1;
                }
                prop_assert!(v.len() <= v.capacity);
                prop_assert_eq!(v.len(), logical_len);
            }
        }
    }
}
