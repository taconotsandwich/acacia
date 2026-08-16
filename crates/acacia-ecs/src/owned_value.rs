use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use acacia_core::{CloneFn, DropFn};

/// One owned, type-erased value in correctly aligned storage.
pub(crate) struct OwnedErasedValue {
    layout: Layout,
    drop_fn: Option<DropFn>,
    clone_fn: Option<CloneFn>,
    data: NonNull<u8>,
    initialized: bool,
}

impl OwnedErasedValue {
    /// Take ownership of the value represented by `source` through a byte copy.
    pub(crate) fn from_bytes(
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
        source: &[u8],
    ) -> Self {
        assert_eq!(
            source.len(),
            layout.size(),
            "erased value source length does not match its layout"
        );

        let mut value = Self::allocate(layout, drop_fn, clone_fn);
        value.as_bytes_mut().copy_from_slice(source);
        value.initialized = true;
        value
    }

    /// Create an independently owned clone of the value represented by `source`.
    pub(crate) fn clone_from_bytes(
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: CloneFn,
        source: &[u8],
    ) -> Self {
        assert_eq!(
            source.len(),
            layout.size(),
            "erased value source length does not match its layout"
        );

        let mut value = Self::allocate(layout, drop_fn, Some(clone_fn));
        let clone_fn = value
            .clone_fn
            .as_ref()
            .expect("clone constructor stores clone glue");
        // SAFETY: `source` is one live value of the registered representation
        // (the caller's contract), `value.data` is fresh aligned storage of the
        // same layout that this owner treats as live once `initialized` is set,
        // and the two allocations cannot overlap.
        unsafe {
            let destination = std::slice::from_raw_parts_mut(
                value.data.as_ptr().cast::<MaybeUninit<u8>>(),
                layout.size(),
            );
            clone_fn.call(source, destination);
        }
        value.initialized = true;
        value
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        // SAFETY: `data` is non-null and aligned, and is valid for `layout.size()`
        // bytes. The aligned dangling ZST pointer is valid for an empty slice.
        unsafe { std::slice::from_raw_parts(self.data.as_ptr(), self.layout.size()) }
    }

    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: exclusive access to the owner grants exclusive access to its
        // allocation. The aligned dangling ZST pointer forms an empty slice.
        unsafe { std::slice::from_raw_parts_mut(self.data.as_ptr(), self.layout.size()) }
    }

    /// Relinquish ownership before calling an infallible transfer operation.
    pub(crate) fn transfer(mut self, transfer: impl FnOnce(&[u8])) {
        self.initialized = false;
        transfer(self.as_bytes());
    }

    /// Relinquish ownership before calling a transfer operation.
    ///
    /// An error leaves ownership with the caller and drops the value. Success
    /// or unwind means the operation took ownership, so only the allocation is
    /// released when this staging owner is dropped.
    pub(crate) fn transfer_with<E>(
        self,
        transfer: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let layout = self.layout;
        let drop_fn = self.drop_fn.clone();
        let clone_fn = self.clone_fn.clone();
        let mut result = None;
        let mut restored = None;
        self.transfer(|data| {
            let transfer_result = transfer(data);
            if transfer_result.is_err() {
                restored = Some(Self::from_bytes(layout, drop_fn, clone_fn, data));
            }
            result = Some(transfer_result);
        });
        let result = result.expect("transfer closure must run");
        drop(restored);
        result
    }

    fn allocate(layout: Layout, drop_fn: Option<DropFn>, clone_fn: Option<CloneFn>) -> Self {
        let data = if layout.size() == 0 {
            NonNull::new(layout.align() as *mut u8).unwrap_or_else(NonNull::dangling)
        } else {
            // SAFETY: the non-zero runtime layout is used unchanged for allocation.
            let pointer = unsafe { alloc(layout) };
            NonNull::new(pointer).unwrap_or_else(|| handle_alloc_error(layout))
        };

        Self {
            layout,
            drop_fn,
            clone_fn,
            data,
            initialized: false,
        }
    }
}

impl Drop for OwnedErasedValue {
    fn drop(&mut self) {
        let was_panicking = std::thread::panicking();
        let drop_result = if self.initialized {
            self.drop_fn.take().map(|drop_fn| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // SAFETY: an initialized owner holds one live value of the
                    // registered layout, and it is never used again after this
                    // drop.
                    unsafe { drop_fn.call(self.as_bytes_mut()) }
                }))
            })
        } else {
            None
        };

        if self.layout.size() > 0 {
            // SAFETY: `data` was allocated with this exact non-zero layout.
            unsafe { dealloc(self.data.as_ptr(), self.layout) };
        }

        if !was_panicking {
            if let Some(Err(payload)) = drop_result {
                std::panic::resume_unwind(payload);
            }
        }
    }
}
