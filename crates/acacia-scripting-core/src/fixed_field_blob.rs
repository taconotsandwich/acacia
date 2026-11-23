//! Fixed-size script field bytes at an address managed code may keep.
//!
//! Managed scripts read and write their fixed-size fields in place, through the
//! address of the blob that holds them. The bytes are a raw allocation, so Rust
//! borrows of the owning store cover only the address, never the bytes, and the
//! address stays the same while the entry moves between maps.
//!
//! Freeing any non-empty blob advances one process-wide generation. Managed code
//! keeps an address together with the generation it read alongside it, and looks
//! the address up again once the generation differs, so no path that drops or
//! replaces a blob has to remember to notify it.

use std::fmt;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// The generation that changes whenever a non-empty blob is freed.
pub fn fixed_field_blob_generation() -> &'static AtomicU64 {
    &GENERATION
}

/// The current value of [`fixed_field_blob_generation`].
pub fn current_fixed_field_blob_generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

pub struct FixedFieldBlob {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: the blob owns its allocation exclusively, like the `Box<[u8]>` it was
// made from. Managed code touches the bytes only on the script thread while the
// world is entered for a dispatch, never concurrently with Rust borrows.
unsafe impl Send for FixedFieldBlob {}
// SAFETY: shared access hands out only `&[u8]`; see the `Send` impl above.
unsafe impl Sync for FixedFieldBlob {}

impl FixedFieldBlob {
    pub fn new(bytes: Vec<u8>) -> Self {
        let len = bytes.len();
        let raw = Box::into_raw(bytes.into_boxed_slice()).cast::<u8>();
        Self {
            ptr: NonNull::new(raw).expect("boxed slice pointer is non-null"),
            len,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The address managed code reads and writes the fields at.
    pub fn address(&self) -> *mut u8 {
        self.ptr.as_ptr()
    }

    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `ptr` and `len` describe the live allocation this blob owns.
        unsafe { std::slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` and `len` describe the live allocation this blob owns, and
        // `&mut self` makes this the only Rust borrow of it.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Clone for FixedFieldBlob {
    fn clone(&self) -> Self {
        Self::new(self.as_slice().to_vec())
    }
}

impl fmt::Debug for FixedFieldBlob {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("FixedFieldBlob")
            .field(&self.as_slice())
            .finish()
    }
}

impl Drop for FixedFieldBlob {
    fn drop(&mut self) {
        if self.len != 0 {
            GENERATION.fetch_add(1, Ordering::AcqRel);
        }
        let slice = std::ptr::slice_from_raw_parts_mut(self.ptr.as_ptr(), self.len);
        // SAFETY: the pointer came from `Box::into_raw` of a slice of this length in
        // `new`, and it is released only here.
        drop(unsafe { Box::from_raw(slice) });
    }
}

#[cfg(test)]
#[path = "tests/fixed_field_blob.rs"]
mod tests;
